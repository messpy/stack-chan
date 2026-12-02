// Appended to the pinned CoreS3 BSP by prepare.py.
pub fn initialize() -> (&'static mut DisplayTy, esp_hal::peripherals::WIFI<'static>, Rng, Option<TouchTy>, Option<SpeakerTy>, Option<(HeadParts, esp_hal::peripherals::CPU_CTRL<'static>, esp_hal::interrupt::software::SoftwareInterrupt<'static,1>)>, Option<crate::runtime::ir::Parts>, Option<esp_hal::i2s::master::I2sRx<'static,Async>>, esp_hal::peripherals::FLASH<'static>, BoardTelemetry, Option<crate::runtime::camera::Parts>, crate::storage::sd::Service) {
    let mut peripherals = esp_hal::init(esp_hal::Config::default().with_cpu_clock(CpuClock::max()));
    // AP/mic link exceeded the internal DRAM stack boundary by ~22 KiB.
    // Leave 32 KiB more room for static tasks/DMA. Runtime heap headroom
    // must be measured on CoreS3 before adding large playback buffers.
    esp_alloc::heap_allocator!(size: 144 * 1024);
    esp_println::logger::init_logger(log::LevelFilter::Info);
    info!("[startup] component=boot state=begin profile=local");
    let mut delay = Delay::new();
    let timg0 = TimerGroup::new(peripherals.TIMG0);
    let sw_int = SoftwareInterruptControl::new(peripherals.SW_INTERRUPT);
    esp_rtos::start(timg0.timer0, sw_int.software_interrupt0);
    let bus = init_i2c_bus(peripherals.I2C0, peripherals.GPIO12, peripherals.GPIO11);
    let aw = init_power(bus);
    info!("[startup] component=power state=done");
    // Probe the SD slot before constructing the exclusive LCD SPI/DMA owner.
    // Keep SD CS high for the remainder of the boot. GPIO35 is SD MISO and LCD DC;
    // both CS lines must be high before changing its direction.
    static SD_SELECT:StaticCell<Output<'static>>=StaticCell::new();
    let sd_cs=SD_SELECT.init(Output::new(peripherals.GPIO4,Level::High,OutputConfig::default()));
    let mut sd_card=None;
    {
        let _lcd_cs=Output::new(peripherals.GPIO3.reborrow(),Level::High,OutputConfig::default());
        match Spi::new(peripherals.SPI2.reborrow(),SpiConfig::default()
            .with_frequency(Rate::from_hz(400_000)).with_mode(SpiMode::_0)){
            Ok(spi)=>{
                let spi=spi.with_sck(peripherals.GPIO36.reborrow())
                    .with_mosi(peripherals.GPIO37.reborrow()).with_miso(peripherals.GPIO35.reborrow());
                sd_card=crate::storage::sd::probe(spi,&mut *sd_cs,Delay::new());
            },
            Err(_)=>warn!("[sd] state=unavailable reason=spi_init"),
        }
    }
    sd_cs.set_high();
    // No flash access. Servo power only in an explicitly opted-in build.
    let display = init_display(peripherals.SPI2, peripherals.DMA_CH1, peripherals.GPIO36,
        peripherals.GPIO37, peripherals.GPIO3, peripherals.GPIO35, aw, &mut delay);
    let sd=crate::storage::sd::Service::discover(display,sd_cs,sd_card);
    let touch = init_touch(bus);
    // BCLK and WS are shared; never connect two independently clocked I2S masters.
    let (speaker,mic)=if crate::network::config::MIC_ENABLED {
        let mic=if aw.borrow_mut().write_reg(Aw9523Reg::P0Output,0b0000_0011).is_ok(){
            init_microphone(bus,peripherals.I2S1,peripherals.DMA_CH0,peripherals.GPIO34,peripherals.GPIO33,peripherals.GPIO0,peripherals.GPIO14,&mut delay)
        }else{None};
        if mic.is_none(){crate::runtime::mic::unavailable();}
        (None,mic)
    }else{
        (init_speaker(bus,peripherals.I2S0,peripherals.DMA_CH0,peripherals.GPIO34,peripherals.GPIO33,peripherals.GPIO13),None)
    };
    info!("[startup] component=local-io state=done touch={} speaker={}",touch.is_some(),speaker.is_some());
    let head = if crate::network::config::SERVO_ENABLED {
        enable_servo_power(bus, &mut delay);
        let parts=init_servo_bus(peripherals.UART2,peripherals.GPIO6,peripherals.GPIO7);
        if parts.pan_present && parts.tilt_present {
            Some((parts,peripherals.CPU_CTRL,sw_int.software_interrupt1))
        } else {
            crate::runtime::head::unavailable();
            None
        }
    } else {None};
    let ir=if crate::network::config::IR_TX_PIN!=0 {
        Some(crate::runtime::ir::Parts(peripherals.RMT,peripherals.GPIO1,peripherals.GPIO2))
    }else{None};
    let mut telemetry=BoardTelemetry{bus};
    if let Some(epoch)=telemetry.read_rtc(){crate::runtime::wall_clock::restore(epoch);info!("[rtc] state=restored");}else{warn!("[rtc] state=unavailable_or_invalid");}
    telemetry.sample_battery();
    // CoreS3 GC0308 DVP uses its own clock. DMA2 is separate from LCD DMA1
    // and audio DMA0. No camera register writes until authenticated capture.
    let camera=if crate::network::config::WEB_TOKEN.len()==32{
        use esp_hal::lcd_cam::{LcdCam,cam::{Camera,Config}};
        let lcd_cam=LcdCam::new(peripherals.LCD_CAM);
        let cfg=Config::default().with_invert_vsync(true);
        match Camera::new(lcd_cam.cam,peripherals.DMA_CH2,cfg){
            Ok(cam)=>{
                let cam=cam.with_pixel_clock(peripherals.GPIO45).with_vsync(peripherals.GPIO46)
                    .with_h_enable(peripherals.GPIO38).with_data0(peripherals.GPIO39)
                    .with_data1(peripherals.GPIO40).with_data2(peripherals.GPIO41)
                    .with_data3(peripherals.GPIO42).with_data4(peripherals.GPIO15)
                    .with_data5(peripherals.GPIO16).with_data6(peripherals.GPIO48)
                    .with_data7(peripherals.GPIO47);
                let (rx,desc,_,_)=esp_hal::dma_buffers!(24576,0);
                match esp_hal::dma::DmaRxBuf::new(desc,rx){
                    Ok(buffer)=>Some(crate::runtime::camera::Parts{camera:cam,buffer,sensor:CameraSensor{bus}}),
                    Err(_)=>{warn!("[camera] state=unavailable reason=buffer");None}
                }
            },
            Err(_)=>{warn!("[camera] state=unavailable reason=controller");None}
        }
    }else{None};
    (display, peripherals.WIFI, Rng::new(), touch, speaker, head, ir, mic, peripherals.FLASH, telemetry,camera,sd)
}

impl ScsHead {
    pub fn super_read_position(&mut self)->Option<stackchan_super_core::motion::Target>{
        if !self.pan_present||!self.tilt_present{return None;}
        let pan=self.pan.current_position().ok()?;
        let tilt=self.tilt.current_position().ok()?;
        Some(stackchan_super_core::motion::Target{pan,tilt})
    }
    pub fn super_command(&mut self,target:stackchan_super_core::motion::Target)->bool{
        use stackchan_super_core::motion::{in_bounds,PERIOD_MS};
        if !self.pan_present||!self.tilt_present||!in_bounds(target){return false;}
        // Program calibrated goals before requesting torque; writes do not wait for ACK.
        if self.pan.set_target_period(PERIOD_MS).is_err()||self.tilt.set_target_period(PERIOD_MS).is_err()
           ||self.pan.set_target_position(target.pan).is_err()||self.tilt.set_target_position(target.tilt).is_err(){return false;}
        self.pan.output_enable().is_ok()&&self.tilt.output_enable().is_ok()
    }
    pub fn super_release(&mut self)->bool{
        let pan=self.pan.output_disable().is_ok();
        let tilt=self.tilt.output_disable().is_ok();
        pan&&tilt
    }
}

// ES7210 control sequence adapted from M5Unified MIT-licensed
// fb20bf98cf73416bf15e004cd4b2237972900f7d src/M5Unified.inl.
// See firmware-rust/device/licenses/M5Unified-LICENSE.txt.
#[inline(never)]
fn init_microphone(
    bus:&'static I2cBusCell,
    i2s:esp_hal::peripherals::I2S1<'static>,
    dma:esp_hal::peripherals::DMA_CH0<'static>,
    bclk:esp_hal::peripherals::GPIO34<'static>,
    ws:esp_hal::peripherals::GPIO33<'static>,
    mclk:esp_hal::peripherals::GPIO0<'static>,
    din:esp_hal::peripherals::GPIO14<'static>,
    delay:&mut Delay,
)->Option<esp_hal::i2s::master::I2sRx<'static,Async>>{
    use embedded_hal::i2c::I2c as _;
    let mut dev=I2cRefCellDevice::new(bus);
    const ADDRESS:u8=0x40;
    const REGS:&[(u8,u8)]=&[
        (0x00,0x41),(0x01,0x1f),(0x06,0x00),(0x07,0x20),(0x08,0x10),
        (0x09,0x30),(0x0a,0x30),(0x20,0x0a),(0x21,0x2a),(0x22,0x0a),
        (0x23,0x2a),(0x02,0xc1),(0x04,0x01),(0x05,0x00),(0x11,0x60),
        (0x40,0x42),(0x41,0x70),(0x42,0x70),(0x43,0x1b),(0x44,0x1b),
        (0x45,0x00),(0x46,0x00),(0x47,0x00),(0x48,0x00),(0x49,0x00),
        (0x4a,0x00),(0x4b,0x00),(0x4c,0xff),(0x01,0x14),
    ];
    if dev.write(ADDRESS,&[0,0xff]).is_err(){warn!("[mic] state=unavailable reason=es7210_reset");return None;}
    delay.delay_ms(10);
    for &(reg,value) in REGS{
        if dev.write(ADDRESS,&[reg,value]).is_err(){
            let _=dev.write(ADDRESS,&[0,0xff]);warn!("[mic] state=unavailable reason=es7210_config");return None;
        }
    }
    let (rx_descriptors,_)=esp_hal::dma_descriptors!(16000,0);
    match I2s::new(i2s,dma,I2sConfig::new_tdm_philips().with_sample_rate(Rate::from_hz(16000))
        .with_data_format(DataFormat::Data16Channel16).with_channels(Channels::STEREO)){
        Ok(i2s)=>Some(i2s.with_mclk(mclk).into_async().i2s_rx.with_bclk(bclk).with_ws(ws).with_din(din).build(rx_descriptors)),
        Err(_)=>{let _=dev.write(ADDRESS,&[0,0xff]);warn!("[mic] state=unavailable reason=i2s_init");None}
    }
}

 // Internal bus stays on core 0. No await while borrowing a RefCell device.
pub struct BoardTelemetry { bus:&'static I2cBusCell }
impl BoardTelemetry {
    fn read_rtc(&mut self)->Option<u64>{
        use embedded_hal::i2c::I2c as _;
        let mut dev=I2cRefCellDevice::new(self.bus);
        let mut control=[0];let mut data=[0;7];
        dev.write_read(0x51,&[0],&mut control).ok()?;
        dev.write_read(0x51,&[2],&mut data).ok()?;
        stackchan_super_core::system::rtc::decode(control[0],data)
    }
    fn save_rtc(&mut self,epoch:u64)->bool{
        use embedded_hal::i2c::I2c as _;
        let Some(data)=stackchan_super_core::system::rtc::encode(epoch) else{return false;};
        let mut dev=I2cRefCellDevice::new(self.bus);
        let mut control=[0];
        if dev.write_read(0x51,&[0],&mut control).is_err(){return false;}
        let mut packet=[0;8];packet[0]=2;packet[1..].copy_from_slice(&data);
        if dev.write(0x51,&packet).is_err(){return false;}
        if control[0]&0x20!=0&&dev.write(0x51,&[0,control[0]&!0x20]).is_err(){return false;}
        drop(dev);
        self.read_rtc().is_some_and(|check|check.abs_diff(epoch)<=3)
    }
    fn sample_battery(&mut self){
        use embedded_hal::i2c::I2c as _;
        let mut dev=I2cRefCellDevice::new(self.bus);
        let mut id=[0];let mut status=[0;2];let mut level=[0];
        let ok=dev.write_read(0x34,&[3],&mut id).is_ok()&&id[0]==0x4a
            &&dev.write_read(0x34,&[0],&mut status).is_ok()&&status[0]&8!=0
            &&dev.write_read(0x34,&[0xa4],&mut level).is_ok()&&level[0]<=100;
        crate::runtime::wall_clock::battery_update(if ok{Some(level[0])}else{None},ok&&(status[1]&0x60)==0x20);
    }
}
#[embassy_executor::task]
pub async fn telemetry(mut board:BoardTelemetry){
    use embassy_time::{Duration,Instant,Timer};
    let mut next=Instant::now().as_millis().saturating_add(5000);
    loop{
        if crate::runtime::wall_clock::take_rtc_write(){
            let ok=crate::runtime::wall_clock::now().is_some_and(|(epoch,_)|board.save_rtc(epoch));
            crate::runtime::wall_clock::rtc_result(ok);
            if ok{info!("[rtc] state=saved_verified");}else{warn!("[rtc] state=save_failed");}
        }
        let now=Instant::now().as_millis();
        if now>=next{board.sample_battery();next=now.saturating_add(5000);}
        Timer::after(Duration::from_millis(250)).await;
    }
}

// CoreS3 official pin map: https://docs.m5stack.com/en/arduino/m5cores3/camera
// GC0308 register sequence adapted from esp32-camera v2.1.3, Apache-2.0.
mod gc0308_regs { include!("gc0308_regs.rs"); }
pub struct CameraSensor{bus:&'static I2cBusCell}
impl CameraSensor{
    fn write(&self,r:u8,v:u8)->bool{
        use embedded_hal::i2c::I2c as _;
        I2cRefCellDevice::new(self.bus).write(0x21,&[r,v]).is_ok()
    }
    fn read(&self,r:u8)->Option<u8>{
        use embedded_hal::i2c::I2c as _;
        let mut v=[0];I2cRefCellDevice::new(self.bus).write_read(0x21,&[r],&mut v).ok()?;Some(v[0])
    }
    pub async fn initialize(&mut self)->bool{
        use embassy_time::{Duration,Timer};
        if !self.write(0xfe,0)||self.read(0)!=Some(0x9b)||!self.write(0xfe,0xf0){return false;}
        Timer::after(Duration::from_millis(80)).await;
        for &(r,v) in gc0308_regs::DEFAULTS{
            if !self.write(r,v){return false;}
            // Yield between I2C writes so touch/audio/timers stay schedulable.
            Timer::after(Duration::from_millis(1)).await;
        }
        Timer::after(Duration::from_millis(80)).await;
        // VGA 640x480 / 5, sensor-side subsampling, RGB565 output.
        for &(r,v) in &[(0xfe,0),(0x24,0xa6),(0x05,0),(0x06,0),(0x07,0),(0x08,0),
            (0x09,1),(0x0a,0xe8),(0x0b,2),(0x0c,0x88),
            (0xfe,1),(0x53,0x80),(0x55,1),(0x54,0x55),(0x56,0),(0x57,0),(0x58,0),(0x59,0),(0xfe,0)]{
            if !self.write(r,v){return false;}
        }
        let ok=self.read(0x24)==Some(0xa6);
        if ok{info!("[camera] state=sensor_configured width=128 height=96");}
        ok
    }
}


// GPIO35 is LCD DC while the display is selected and SD MISO only while
// BOTH chip selects have been deasserted and the GPIO output driver is off.
// Every read is synchronous and bounded; this method is called solely by
// the display-owning task after its previous async DMA write has completed.
static SHARED_SPI_FAULT:core::sync::atomic::AtomicBool=core::sync::atomic::AtomicBool::new(false);
impl DisplayTy{
    pub(crate) fn sd_sector(&mut self,sd_cs:&mut Output<'static>,card:&stackchan_super_core::storage::sdcard::Card,lba:u32,out:&mut[u8;512])->Result<(),stackchan_super_core::storage::sdcard::Error>{
        use stackchan_super_core::storage::sdcard::Error;
        use core::sync::atomic::Ordering;
        if SHARED_SPI_FAULT.load(Ordering::Relaxed){return Err(Error::Io)}
        let (bus,dc,lcd_cs)=self.0.super_parts_mut();
        lcd_cs.set_high();sd_cs.set_high();
        dc.set_output_enable(false);dc.set_input_enable(true);
        let slow=SpiConfig::default().with_frequency(Rate::from_mhz(10)).with_mode(SpiMode::_0);
        let fast=SpiConfig::default().with_frequency(Rate::from_mhz(40)).with_mode(SpiMode::_0);
        let result=if bus.apply_config(&slow).is_ok(){crate::storage::sd::read_sector(&mut *bus,&mut *sd_cs,card,lba,out)}else{Err(Error::Io)};
        sd_cs.set_high();
        // Eight clocks while deselected allow the card to release MISO.
        // On a failed release never turn GPIO35 back into a driven output.
        if bus.write(&[0xff]).is_err()||bus.apply_config(&fast).is_err(){
            SHARED_SPI_FAULT.store(true,Ordering::Relaxed);
            warn!("[sd] state=bus_fault reason=release_or_restore");
            return Err(Error::Io)
        }
        dc.set_input_enable(false);dc.set_low();dc.set_output_enable(true);lcd_cs.set_low();
        result
    }
}

// Appended to the pinned CoreS3 BSP by prepare.py.
pub fn initialize() -> (&'static mut DisplayTy, esp_hal::peripherals::WIFI<'static>, Rng, Option<TouchTy>, Option<SpeakerTy>, Option<(HeadParts, esp_hal::peripherals::CPU_CTRL<'static>, esp_hal::interrupt::software::SoftwareInterrupt<'static,1>)>, Option<crate::runtime::ir::Parts>, Option<esp_hal::i2s::master::I2sRx<'static,Async>>, esp_hal::peripherals::FLASH<'static>) {
    let peripherals = esp_hal::init(esp_hal::Config::default().with_cpu_clock(CpuClock::max()));
    esp_alloc::heap_allocator!(size: 176 * 1024);
    esp_println::logger::init_logger(log::LevelFilter::Info);
    info!("[startup] component=boot state=begin profile=local");
    let mut delay = Delay::new();
    let timg0 = TimerGroup::new(peripherals.TIMG0);
    let sw_int = SoftwareInterruptControl::new(peripherals.SW_INTERRUPT);
    esp_rtos::start(timg0.timer0, sw_int.software_interrupt0);
    let bus = init_i2c_bus(peripherals.I2C0, peripherals.GPIO12, peripherals.GPIO11);
    let aw = init_power(bus);
    info!("[startup] component=power state=done");
    // No flash access. Servo power only in an explicitly opted-in build.
    let display = init_display(peripherals.SPI2, peripherals.DMA_CH1, peripherals.GPIO36,
        peripherals.GPIO37, peripherals.GPIO3, peripherals.GPIO35, aw, &mut delay);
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
    (display, peripherals.WIFI, Rng::new(), touch, speaker, head, ir, mic, peripherals.FLASH)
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

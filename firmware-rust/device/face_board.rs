// Appended to the pinned CoreS3 BSP by prepare.py.
pub fn init_face_only() -> (&'static mut DisplayTy, esp_hal::peripherals::WIFI<'static>, Rng, Option<TouchTy>, Option<SpeakerTy>, Option<(HeadParts, esp_hal::peripherals::CPU_CTRL<'static>, esp_hal::interrupt::software::SoftwareInterrupt<'static,1>)>, Option<crate::super_runtime::ir::Parts>) {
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
    let speaker = init_speaker(bus, peripherals.I2S0, peripherals.DMA_CH0, peripherals.GPIO34, peripherals.GPIO33, peripherals.GPIO13);
    info!("[startup] component=local-io state=done touch={} speaker={}",touch.is_some(),speaker.is_some());
    let head = if crate::super_network::config::SERVO_ENABLED {
        enable_servo_power(bus, &mut delay);
        let parts=init_servo_bus(peripherals.UART2,peripherals.GPIO6,peripherals.GPIO7);
        if parts.pan_present && parts.tilt_present {
            Some((parts,peripherals.CPU_CTRL,sw_int.software_interrupt1))
        } else {
            crate::super_runtime::head::unavailable();
            None
        }
    } else {None};
    let ir=if crate::super_network::config::IR_TX_PIN!=0 {
        Some(crate::super_runtime::ir::Parts(peripherals.RMT,peripherals.GPIO1,peripherals.GPIO2))
    }else{None};
    (display, peripherals.WIFI, Rng::new(), touch, speaker, head, ir)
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

// Appended to the pinned CoreS3 BSP by prepare.py.
pub fn init_face_only() -> (&'static mut DisplayTy, esp_hal::peripherals::WIFI<'static>, Rng) {
    let peripherals = esp_hal::init(esp_hal::Config::default().with_cpu_clock(CpuClock::max()));
    esp_alloc::heap_allocator!(size: 176 * 1024);
    esp_println::logger::init_logger(log::LevelFilter::Info);
    info!("[startup] component=boot state=begin profile=face-only");
    let mut delay = Delay::new();
    let timg0 = TimerGroup::new(peripherals.TIMG0);
    let sw_int = SoftwareInterruptControl::new(peripherals.SW_INTERRUPT);
    esp_rtos::start(timg0.timer0, sw_int.software_interrupt0);
    let bus = init_i2c_bus(peripherals.I2C0, peripherals.GPIO12, peripherals.GPIO11);
    let aw = init_power(bus);
    info!("[startup] component=power state=done");
    // No servo power/probe, no speaker configuration, no Wi-Fi, no flash access.
    let display = init_display(peripherals.SPI2, peripherals.DMA_CH1, peripherals.GPIO36,
        peripherals.GPIO37, peripherals.GPIO3, peripherals.GPIO35, aw, &mut delay);
    (display, peripherals.WIFI, Rng::new())
}

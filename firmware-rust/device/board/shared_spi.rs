// Both consumers run on the Core 0 executor. Hold this mutex for an entire
// LCD window (including DMA completion), or a synchronous SD filesystem step.
use embassy_sync::{blocking_mutex::raw::NoopRawMutex, mutex::Mutex as LocalMutex};
use esp_hal::gpio::Flex;
use stackchan_super_core::storage::sdcard::{Card, Error as SdError, Spi as SdSpi};
use crate::storage::sd::{self, SharedBus, SharedCardBlocks};

type LcdDriverTy =
    Ili9342Dma<SpiDmaBus<'static, Async>, Flex<'static>, Output<'static>, LcdRstTy>;

pub struct DisplayTy(LocalMutex<NoopRawMutex, DisplayBus>);

struct DisplayBus {
    lcd: LcdDriverTy,
    sd: Option<(Card, Output<'static>)>,
    lcd_ready: bool,
}

impl DisplayTy {
    fn new(lcd: LcdDriverTy) -> Self {
        Self(LocalMutex::new(DisplayBus { lcd, sd: None, lcd_ready: true }))
    }

    fn attach_sd(&self, card: Option<Card>, cs: Output<'static>) {
        let mut owner = self.0.try_lock().expect("boot owns SPI2");
        owner.sd = card.map(|card| (card, cs));
        let DisplayBus { lcd, sd: card, lcd_ready } = &mut *owner;
        let state = if let Some((card, cs)) = card {
            let mut port = SdPort::new(lcd, cs);
            let mut blocks = SharedCardBlocks::new(card, &mut port);
            let state = sd::probe_volume(&mut blocks);
            *lcd_ready = port.restored;
            state
        } else {
            sd::State::Unavailable
        };
        sd::publish(state);
    }

    pub async fn blit(&self, x: i32, y: i32, w: u32, h: u32, pixels: &[u8])
        -> Result<(), m5drivers_rs::Ili9342DmaError>
    {
        let mut owner = self.0.lock().await;
        if !owner.lcd_ready {
            return Err(m5drivers_rs::Ili9342DmaError::Spi(embedded_hal::spi::ErrorKind::Other));
        }
        owner.lcd.bus_and_pins().2.set_low();
        let result = owner.lcd.blit(x as u16, y as u16, w as u16, h as u16, pixels).await;
        owner.lcd.bus_and_pins().2.set_high();
        result
    }

    pub async fn with_sd<R>(&self, operation: impl FnOnce(&mut dyn
        stackchan_super_core::storage::fat32::Blocks) -> Result<R, SdError>) -> Result<R, SdError>
    {
        let mut owner = self.0.lock().await;
        let DisplayBus { lcd, sd, lcd_ready } = &mut *owner;
        if !*lcd_ready {
            return Err(SdError::Io);
        }
        let (card, cs) = sd.as_mut().ok_or(SdError::Io)?;
        let mut bus = SdPort::new(lcd, cs);
        let result = operation(&mut SharedCardBlocks::new(card, &mut bus));
        *lcd_ready = bus.restored;
        result
    }
    /// Wait for any in-flight LCD DMA before a synchronous filesystem step.
    /// The upload task does not yield again during that step.
    pub(crate) async fn wait_for_sd(&self) {
        drop(self.0.lock().await);
    }

    fn upload_io<R>(&self, operation: impl FnOnce(&mut SharedCardBlocks<'_, SdPort<'_>>) -> Result<R, SdError>)
        -> Result<R, SdError>
    {
        let mut owner = self.0.try_lock().map_err(|_| SdError::Io)?;
        let DisplayBus { lcd, sd, lcd_ready } = &mut *owner;
        if !*lcd_ready { return Err(SdError::Io); }
        let (card, cs) = sd.as_mut().ok_or(SdError::Io)?;
        let mut port = SdPort::new(lcd, cs);
        let result = operation(&mut SharedCardBlocks::new(card, &mut port));
        *lcd_ready = port.restored;
        result
    }

    pub(crate) fn sd_cid(&self) -> Result<[u8; 16], SdError> {
        self.upload_io(|io| io.cid())
    }

    pub(crate) fn upload_read(&self, lba: u32, out: &mut [u8; 512]) -> Result<(), SdError> {
        use stackchan_super_core::storage::fat32::Blocks;
        self.upload_io(|io| io.read(lba, out))
    }

    pub(crate) fn upload_write(&self, lba: u32, data: &[u8; 512]) -> Result<(), SdError> {
        self.upload_io(|io| io.write_verified(lba, data))
    }

    pub async fn rename_sd_audio(&self, source: &str, new_name: &str) -> Result<(), &'static str> {
        let mut owner = self.0.lock().await;
        if crate::storage::request::commit_requested() || !crate::runtime::save_safe() {
            return Err("device_busy");
        }
        let basename = source.rsplit('/').next().ok_or("invalid_file")?;
        if crate::runtime::references_sound_name(basename)
            || crate::storage::request::references_sound_name(basename) {
            return Err("sound_file_in_use");
        }
        let DisplayBus { lcd, sd, lcd_ready } = &mut *owner;
        if !*lcd_ready { return Err("sd_unavailable_or_read_failed"); }
        let (card, cs) = sd.as_mut().ok_or("sd_unavailable_or_read_failed")?;
        let mut bus = SdPort::new(lcd, cs);
        let result = (|| {
            let plan = stackchan_super_core::storage::fat32::plan_audio_rename(
                &mut SharedCardBlocks::new(card, &mut bus), source, new_name)
                .map_err(|err| match err {
                    SdError::AlreadyExists => "destination_exists",
                    SdError::Unsupported => "rename_requires_existing_long_name_in_one_sector",
                    SdError::Address => "invalid_file_or_name",
                    SdError::Timeout => "sd_read_timeout",
                    _ => "sd_unavailable_or_read_failed",
                })?;
            SharedCardBlocks::new(card, &mut bus).replace_directory_sector(&plan)
                .map_err(|_| "rename_write_or_verify_failed_check_directory")
        })();
        *lcd_ready = bus.restored;
        result
    }

}

fn init_sd_card(spi: Spi<'_, Blocking>, cs: &mut Output<'static>) -> Result<Card, SdError> {
    struct BootPort<'bus, 'pin> {
        spi: Spi<'bus, Blocking>,
        cs: &'pin mut Output<'static>,
    }

    impl SdSpi for BootPort<'_, '_> {
        fn select(&mut self, active: bool) -> Result<(), SdError> {
            self.cs.set_level(if active { Level::Low } else { Level::High });
            Ok(())
        }

        fn transfer(&mut self, byte: u8) -> Result<u8, SdError> {
            use embedded_hal::spi::SpiBus;
            let mut data = [byte];
            self.spi.transfer_in_place(&mut data).map_err(|_| SdError::Io)?;
            Ok(data[0])
        }

        fn delay_ms(&mut self, ms: u32) {
            Delay::new().delay_millis(ms);
        }
    }

    Card::init(&mut BootPort { spi, cs })
}

struct SdPort<'a> {
    spi: &'a mut SpiDmaBus<'static, Async>,
    dc: &'a mut Flex<'static>,
    lcd_cs: &'a mut Output<'static>,
    sd_cs: &'a mut Output<'static>,
    restored: bool,
    read_started: embassy_time::Instant,
}

impl<'a> SdPort<'a> {
    fn new(lcd: &'a mut LcdDriverTy, sd_cs: &'a mut Output<'static>) -> Self {
        let (spi, dc, lcd_cs) = lcd.bus_and_pins();
        Self { spi, dc, lcd_cs, sd_cs, restored: true, read_started: embassy_time::Instant::now() }
    }

    fn clock(&mut self, hz: u32) -> Result<(), SdError> {
        self.spi.apply_config(&SpiConfig::default().with_frequency(Rate::from_hz(hz))
            .with_mode(SpiMode::_0)).map_err(|_| SdError::Io)
    }

    fn switch(&mut self) -> Result<(), SdError> {
        if !self.restored {
            return Err(SdError::Io);
        }
        // The DMA bus methods wait for the last SPI bit before returning.
        self.lcd_cs.set_high();
        self.sd_cs.set_high();
        self.dc.set_output_enable(false);
        self.dc.set_input_enable(true);
        self.restored = false;
        self.read_started = embassy_time::Instant::now();
        self.clock(10_000_000)
    }
}

impl SdSpi for SdPort<'_> {
    fn select(&mut self, active: bool) -> Result<(), SdError> {
        self.sd_cs.set_level(if active { Level::Low } else { Level::High });
        Ok(())
    }

    fn transfer(&mut self, byte: u8) -> Result<u8, SdError> {
        let mut data = [byte];
        self.spi.transfer_in_place(&mut data).map_err(|_| SdError::Io)?;
        Ok(data[0])
    }

    fn write_bytes(&mut self, data: &[u8]) -> Result<(), SdError> {
        self.spi.write(data).map_err(|_| SdError::Io)
    }

    fn write_wait_expired(&self) -> bool {
        self.read_started.elapsed().as_millis() >= 250
    }

    fn data_wait_expired(&self) -> bool {
        self.read_started.elapsed().as_millis() >= 25
    }

    fn read_bytes(&mut self, data: &mut [u8]) -> Result<(), SdError> {
        data.fill(0xff);
        self.spi.transfer_in_place(data).map_err(|_| SdError::Io)
    }

    fn delay_ms(&mut self, ms: u32) {
        Delay::new().delay_millis(ms);
    }
}

impl SharedBus for SdPort<'_> {
    fn acquire_sd(&mut self) -> Result<(), SdError> {
        self.switch()
    }

    fn release_sd(&mut self) -> Result<(), SdError> {
        self.sd_cs.set_high();
        // Eight idle clocks allow the SD card to release MISO before GPIO35
        // becomes an output, including after a failed read.
        let released = self.transfer(0xff);
        let clock = self.clock(40_000_000);
        if released.is_ok() {
            self.dc.set_input_enable(false);
            self.dc.set_output_enable(true);
        }
        self.restored = released.is_ok() && clock.is_ok();
        released.and(clock)
    }
}

impl m5stack_avatar_rs::stackchan::AsyncDisplay for DisplayTy {
    type Error = m5drivers_rs::Ili9342DmaError;

    fn dimensions(&self) -> (i32, i32) {
        (320, 240)
    }

    async fn fill_rect(&mut self, x: i32, y: i32, w: u32, h: u32, color: u16)
        -> Result<(), Self::Error>
    {
        let mut owner = self.0.lock().await;
        if !owner.lcd_ready {
            return Err(m5drivers_rs::Ili9342DmaError::Spi(embedded_hal::spi::ErrorKind::Other));
        }
        owner.lcd.bus_and_pins().2.set_low();
        let result = owner.lcd.fill_rect(x as u16, y as u16, w as u16, h as u16, color).await;
        owner.lcd.bus_and_pins().2.set_high();
        result
    }

    async fn blit(&mut self, x: i32, y: i32, w: u32, h: u32, pixels: &[u8])
        -> Result<(), Self::Error>
    {
        DisplayTy::blit(self, x, y, w, h, pixels).await
    }
}

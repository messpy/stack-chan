//! Physical flash adapter. Construct only after partition verification.
//! Caller must quiesce Wi-Fi before erase/program; never use default NVS offsets.
use embedded_storage::nor_flash::{NorFlash, ReadNorFlash};
use esp_hal::peripherals::FLASH;
use esp_storage::FlashStorage;
use stackchan_super_core::storage::{FlashIo, StorageError};

pub struct EspFlash(FlashStorage<'static>);
impl EspFlash {
    pub fn new(flash: FLASH<'static>) -> Self {
        Self(FlashStorage::new(flash).multicore_auto_park())
    }
}
impl FlashIo for EspFlash {
    fn capacity(&self) -> u32 { ReadNorFlash::capacity(&self.0) as u32 }
    fn erase_size(&self) -> u32 { <FlashStorage<'static> as NorFlash>::ERASE_SIZE as u32 }
    fn write_size(&self) -> u32 { <FlashStorage<'static> as NorFlash>::WRITE_SIZE as u32 }
    fn read(&mut self, offset:u32, out:&mut [u8])->Result<(),StorageError>{
        ReadNorFlash::read(&mut self.0,offset,out).map_err(|_|StorageError::Io)
    }
    fn erase(&mut self, from:u32,to:u32)->Result<(),StorageError>{
        NorFlash::erase(&mut self.0,from,to).map_err(|_|StorageError::Io)
    }
    fn program(&mut self,offset:u32,data:&[u8])->Result<(),StorageError>{
        NorFlash::write(&mut self.0,offset,data).map_err(|_|StorageError::Io)
    }
}

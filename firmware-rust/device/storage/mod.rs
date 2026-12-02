pub mod flash;
pub mod partition;

use stackchan_super_core::storage::{FlashIo, StorageError, multi::{Settings, Store}};
use esp_hal::peripherals::FLASH;
pub fn open(peripheral: FLASH<'static>) -> Result<Store<flash::EspFlash>, StorageError> {
    let mut flash=flash::EspFlash::new(peripheral);
    // ESP-IDF default partition table location; custom layouts are unsupported.
    let mut table=[0u8;3072];
    flash.read(0x8000,&mut table)?;
    let (base,len)=partition::locate(&table,flash.capacity())?;
    Store::new(flash,base,len)
}
pub type SettingsStore = Store<flash::EspFlash>;
pub fn restore(peripheral: FLASH<'static>) -> (Option<SettingsStore>, Settings) {
    match open(peripheral) {
        Ok(mut store) => match store.load() {
            Ok(Some((_,settings))) => {log::info!("[storage] state=restored");(Some(store),settings)}
            Ok(None) => {log::info!("[storage] state=defaults reason=empty");(Some(store),Settings::default())}
            Err(_) => {log::warn!("[storage] state=defaults reason=read_failed");(None,Settings::default())}
        },
        Err(_) => {log::warn!("[storage] state=defaults reason=unavailable");(None,Settings::default())}
    }
}

pub mod request;

pub mod sd;

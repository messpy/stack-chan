//! Local integration: native face, touch, tone, timer and optional Wi-Fi.
#![no_std]
#![no_main]
extern crate alloc;
use esp_alloc as _;
use esp_backtrace as _;
mod board;
mod head;
mod shared_state;
mod tasks;
mod face;
mod network;
mod runtime;
esp_bootloader_esp_idf::esp_app_desc!();
mod boot;

#[esp_hal::main]
fn main() -> ! {
    boot::start()
}

mod storage;

mod api;

mod usb_rpc;

use stackchan_super_core::audio::{sound_path, sound_selection};

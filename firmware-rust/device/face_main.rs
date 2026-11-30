//! Minimal boot image: power, LCD, and native SimpleFace only.
#![no_std]
#![no_main]
extern crate alloc;
use esp_alloc as _;
use esp_backtrace as _;
use static_cell::StaticCell;
use log::info;
mod board;
mod head;
mod shared_state;
mod tasks;
mod super_face;
mod super_network;
esp_bootloader_esp_idf::esp_app_desc!();
static EXECUTOR: StaticCell<esp_rtos::embassy::Executor> = StaticCell::new();

#[esp_hal::main]
fn main() -> ! {
    let (display, wifi, rng) = board::init_face_only();
    info!("[startup] component=display state=done");
    let executor = EXECUTOR.init(esp_rtos::embassy::Executor::new());
    executor.run(move |spawner| {
        spawner.spawn(super_face::render(display).unwrap());
        info!("[startup] component=face-task state=spawned");
        spawner.spawn(super_network::run(spawner, wifi, rng).unwrap());
    })
}

//! Local integration: native face, touch, tone, timer and optional Wi-Fi.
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
mod super_runtime;
esp_bootloader_esp_idf::esp_app_desc!();
const HEAD_STACK_SIZE:usize=8192;
static HEAD_STACK:StaticCell<esp_hal::system::Stack<HEAD_STACK_SIZE>>=StaticCell::new();
static HEAD_EXECUTOR:StaticCell<esp_rtos::embassy::Executor>=StaticCell::new();
static EXECUTOR: StaticCell<esp_rtos::embassy::Executor> = StaticCell::new();

#[esp_hal::main]
fn main() -> ! {
    let (display, wifi, rng, touch, speaker, head, ir, mic) = board::init_face_only();
    super_runtime::init(speaker.is_some(),touch.is_some());
    info!("[startup] component=display state=done");
    if let Some((parts,cpu,interrupt))=head {
        let stack=HEAD_STACK.init(esp_hal::system::Stack::new());
        esp_rtos::start_second_core(cpu,interrupt,stack,move || {
            let driver=board::make_head(parts);
            let executor=HEAD_EXECUTOR.init(esp_rtos::embassy::Executor::new());
            executor.run(|s|s.spawn(super_runtime::head::run(driver).unwrap()))
        });
    }
    let executor = EXECUTOR.init(esp_rtos::embassy::Executor::new());
    executor.run(move |spawner| {
        spawner.spawn(super_face::render(display).unwrap());
        info!("[startup] component=face-task state=spawned");
        spawner.spawn(super_runtime::clock().unwrap());
        if let Some(touch)=touch {spawner.spawn(super_runtime::input(touch).unwrap());}
        if let Some(speaker)=speaker {spawner.spawn(super_runtime::audio(speaker).unwrap());}
        if let Some(ir)=ir {spawner.spawn(super_runtime::ir::run(ir,super_network::config::IR_TX_PIN).unwrap());}
        if let Some(mic)=mic {spawner.spawn(super_runtime::mic::run(mic).unwrap());}
        spawner.spawn(super_network::run(spawner, wifi, rng).unwrap());
    })
}

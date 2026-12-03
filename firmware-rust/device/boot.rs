//! Application startup and task registration.
use crate::{board, face, network, runtime};
use static_cell::StaticCell;
use log::info;
const HEAD_STACK_SIZE:usize=8192;
static HEAD_STACK:StaticCell<esp_hal::system::Stack<HEAD_STACK_SIZE>>=StaticCell::new();
static HEAD_EXECUTOR:StaticCell<esp_rtos::embassy::Executor>=StaticCell::new();
static EXECUTOR: StaticCell<esp_rtos::embassy::Executor> = StaticCell::new();

pub fn start() -> ! {
    let (display, wifi, rng, touch, speaker, head, ir, mic, flash, telemetry,camera,usb) = board::initialize();
    let (store, settings) = crate::storage::restore(flash);
    runtime::init(speaker.is_some(),touch.is_some());
    runtime::restore_volume(settings.volume);
    runtime::restore_sounds(settings.sounds);
    runtime::restore_alarms(&settings);
    let _=face::set_appearance(settings.appearance);
    info!("[startup] component=display state=done");
    if let Some((parts,cpu,interrupt))=head {
        let stack=HEAD_STACK.init(esp_hal::system::Stack::new());
        esp_rtos::start_second_core(cpu,interrupt,stack,move || {
            let driver=board::make_head(parts);
            let executor=HEAD_EXECUTOR.init(esp_rtos::embassy::Executor::new());
            executor.run(|s|s.spawn(runtime::head::run(driver).unwrap()))
        });
    }
    let executor = EXECUTOR.init(esp_rtos::embassy::Executor::new());
    executor.run(move |spawner| {
        spawner.spawn(face::render(display).unwrap());
        info!("[startup] component=face-task state=spawned");
        spawner.spawn(runtime::clock().unwrap());
        spawner.spawn(runtime::jobs::run().unwrap());
        spawner.spawn(board::telemetry(telemetry).unwrap());
        if let Some(touch)=touch {spawner.spawn(runtime::input(touch).unwrap());}
        if let Some(speaker)=speaker {spawner.spawn(runtime::audio(speaker, display).unwrap());}
        if let Some(ir)=ir {spawner.spawn(runtime::ir::run(ir,network::config::IR_TX_PIN).unwrap());}
        if let Some(mic)=mic {spawner.spawn(runtime::mic::run(mic).unwrap());}
        if let Some(camera)=camera {spawner.spawn(runtime::camera::run(camera).unwrap());}
        spawner.spawn(crate::usb_rpc::run(usb, display).unwrap());
        spawner.spawn(network::run(spawner, wifi, rng, store, settings).unwrap());
    })
}

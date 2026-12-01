//! Independent Wi-Fi task. No cloud or persistent writes; authenticated HTTP only in AP mode.
pub(crate) mod config;
mod dhcp;
mod station;
mod access_point;
mod web;
use embassy_executor::Spawner;
use embassy_net::{Runner, StackResources};
use esp_hal::{peripherals::WIFI, rng::Rng};
use esp_radio::wifi::{self, Interface};
use log::{info,warn};
use static_cell::StaticCell;
use stackchan_super_core::network::wifi::{Mode, validate};

static RESOURCES: StaticCell<StackResources<3>> = StaticCell::new();

#[embassy_executor::task]
async fn runner(mut runner: Runner<'static, Interface<'static>>) {
    runner.run().await;
}

#[embassy_executor::task]
pub async fn run(spawner: Spawner, radio: WIFI<'static>, rng: Rng, _store: Option<crate::storage::SettingsStore>, _settings: stackchan_super_core::storage::multi::Settings) {
    let mode = config::MODE;
    if validate(mode, config::SSID, config::PASSWORD).is_err() {
        warn!("[wifi] state=failed reason=invalid_config");
        return;
    }
    if mode == Mode::Off {
        info!("[wifi] state=disabled");
        return;
    }
    info!("[wifi] state=starting mode={:?}", mode);
    let (controller, interfaces) = match wifi::new(radio, Default::default()) {
        Ok(parts) => parts,
        Err(_) => { warn!("[wifi] state=failed reason=radio_init"); return; }
    };
    let seed = ((rng.random() as u64) << 32) | rng.random() as u64;
    match mode {
        Mode::Station => station::run(spawner, controller, interfaces.station, seed).await,
        Mode::AccessPoint => access_point::run(spawner, controller, interfaces.access_point, seed).await,
        Mode::Off => {}
    }
}

pub mod control;

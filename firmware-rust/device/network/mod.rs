//! Independent Wi-Fi task. No cloud or persistent writes; authenticated HTTP only in AP mode.
pub(crate) mod config;
mod dhcp;
mod station;
mod access_point;
mod web;
use embassy_executor::Spawner;
use embassy_net::StackResources;
use esp_hal::{peripherals::WIFI, rng::Rng};
use esp_radio::wifi;
use log::{info,warn};
use stackchan_super_core::network::wifi::{Mode, validate};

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
    let (mut controller, interfaces) = match wifi::new(radio, Default::default()) {
        Ok(parts) => parts,
        Err(_) => { warn!("[wifi] state=failed reason=radio_init"); return; }
    };
    let seed = ((rng.random() as u64) << 32) | rng.random() as u64;
    // A fresh stack per session; Interface is Copy in esp-radio 0.18.
    let mut current = mode;
    loop {
        let mut resources=StackResources::<3>::new();
        let session_ended = match current {
        Mode::Station => station::run(spawner, &mut controller, interfaces.station, seed, &mut resources).await,
        Mode::AccessPoint => access_point::run(spawner, &mut controller, interfaces.access_point, seed, &mut resources).await,
        Mode::Off => true,
    };
        if !session_ended {
            warn!("[wifi] state=blocked reason=session_failed");
            break;
        }
        current = match current {
            Mode::Station if validate(Mode::AccessPoint, config::AP_SSID, config::AP_PASSWORD).is_ok()
                && !config::WEB_TOKEN.is_empty() => Mode::AccessPoint,
            Mode::AccessPoint if mode == Mode::Station => Mode::Station,
            _ => {
                info!("[wifi] state=offline reason=no_next_profile");
                break;
            }
        };
        info!("[wifi] state=switching target={:?}", current);
    }
    // Drop deinitializes Wi-Fi; no persistent writes are permitted here.
    drop(controller);
}
 
pub mod control;

//! Independent Wi-Fi task. No cloud; explicit settings commits require checked radio shutdown; authenticated HTTP only in AP mode.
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
pub async fn run(spawner: Spawner, radio: WIFI<'static>, rng: Rng, mut store: Option<crate::storage::SettingsStore>, settings: stackchan_super_core::storage::multi::Settings) {
    if store.is_some() { crate::storage::request::initialize(settings); }
    let profiles = || settings.profiles.iter().filter_map(|p| {
        let ssid = core::str::from_utf8(p.ssid.get(..usize::from(p.ssid_len))?).ok()?;
        let password = core::str::from_utf8(p.password.get(..usize::from(p.password_len))?).ok()?;
        if validate(Mode::Station, ssid, password).is_ok() && password.len() >= 8 {
            Some((ssid, password))
        } else { None }
    });
    let restored = profiles().next();
    let first = restored.or_else(|| {
        if !settings.wifi_configured && config::MODE == Mode::Station { Some((config::SSID, config::PASSWORD)) } else { None }
    });
    let mut sta = first;
    let mut remaining = profiles().skip(1);
    let mode = if restored.is_some() { Mode::Station } else if settings.wifi_configured {Mode::Off} else { config::MODE };
    if mode!=Mode::Off && validate(mode, if mode == Mode::Station { sta.map(|p| p.0).unwrap_or("") } else { config::SSID }, if mode == Mode::Station { sta.map(|p| p.1).unwrap_or("") } else { config::PASSWORD }).is_err() {
        warn!("[wifi] state=failed reason=invalid_config");
        crate::storage::request::disable();return;
    }
    // Never start a provisioning AP with missing credentials or credentials
    // shared with any known station. No passwords or SSIDs are logged.
    let ap_allowed=validate(Mode::AccessPoint,config::AP_SSID,config::AP_PASSWORD).is_ok()
        && config::WEB_TOKEN.len()==32
        && profiles().all(|(s,p)|s!=config::AP_SSID&&p!=config::AP_PASSWORD)
        && (config::MODE!=Mode::Station || (config::SSID!=config::AP_SSID&&config::PASSWORD!=config::AP_PASSWORD));
    let mut current=mode;
    let mut return_to_station=false;
    if mode==Mode::AccessPoint&&!ap_allowed{control::publish(control::State::Unavailable,false);warn!("[wifi] state=disabled reason=invalid_ap_credentials");crate::storage::request::disable();return;}
    if mode == Mode::Off {
        control::publish(if ap_allowed{control::State::OfflineReady}else{control::State::Unavailable},ap_allowed);
        info!("[wifi] state=offline reason=manual_ap_available");
        loop {
            match control::wait().await{control::Request::SaveSettings=>{commit_reset(&mut store).await;},control::Request::StartAp if ap_allowed=>break,_=>{}}
        }
        current=Mode::AccessPoint;
    }
    info!("[wifi] state=starting mode={:?}", current);
    let (mut controller, interfaces) = match wifi::new(radio, Default::default()) {
        Ok(parts) => parts,
        Err(_) => { control::publish(control::State::Failed,false);warn!("[wifi] state=failed reason=radio_init"); crate::storage::request::disable();return; }
    };
    let seed = ((rng.random() as u64) << 32) | rng.random() as u64;
    // A fresh stack per session; Interface is Copy in esp-radio 0.18.
    loop {
        if current==Mode::Station {control::publish(control::State::Station,ap_allowed);}
        let mut resources=StackResources::<3>::new();
        let session_ended = match current {
        Mode::Station => match sta {
            Some((ssid,password)) => match station::run(spawner, &mut controller, interfaces.station, seed, &mut resources, ssid, password).await {
                station::Exit::Exhausted => {
                    if let Some(next) = remaining.next() {
                        sta = Some(next);
                        info!("[wifi] state=retry reason=next_saved_profile");
                        continue;
                    }
                    return_to_station=false;
                    true
                }
                station::Exit::ManualAp => {return_to_station=true;true},
                station::Exit::SaveSettings => true,
                station::Exit::Failed => false,
            },
            None => false,
        },
        Mode::AccessPoint => access_point::run(spawner, &mut controller, interfaces.access_point, seed, &mut resources).await,
        Mode::Off => true,
    };
        if crate::storage::request::commit_ready(){break;}
        if !session_ended {
            control::publish(control::State::Failed,false);
            warn!("[wifi] state=blocked reason=session_failed");
            break;
        }
        if current==Mode::AccessPoint{crate::runtime::sound::clip_clear();let _=crate::storage::request::cancel();}
        current = match current {
            Mode::Station if validate(Mode::AccessPoint, config::AP_SSID, config::AP_PASSWORD).is_ok()
                && ap_allowed => Mode::AccessPoint,
            Mode::AccessPoint if return_to_station && first.is_some() => {
                sta = first;
                remaining = profiles().skip(1);
                Mode::Station
            },
            Mode::AccessPoint if ap_allowed => {
                // A checked mode change stops AP beacons and removes the AP.
                // The controller stays owned and initialized. Never connect the
                // parked STA, and never treat this as radio shutdown for Flash.
                let parked=wifi::Config::Station(wifi::sta::StationConfig::default()
                    .with_ssid(config::AP_SSID).with_password(config::AP_PASSWORD.into())
                    .with_auth_method(wifi::AuthenticationMethod::Wpa2Personal));
                if controller.set_config(&parked).is_err(){
                    control::publish(control::State::Failed,false);
                    warn!("[wifi] state=failed reason=park_config");break;
                }
                let _=crate::storage::request::cancel();
                control::publish(control::State::OfflineReady,true);
                info!("[wifi] state=parked ap=false radio_initialized=true flash_allowed=false");
                loop{if matches!(control::wait().await,control::Request::StartAp|control::Request::SaveSettings){break;}}
                if crate::storage::request::commit_ready(){break;}
                Mode::AccessPoint
            }
            _ => {
                control::publish(control::State::Stopped,false);
                info!("[wifi] state=stopped reason=no_next_profile");
                break;
            }
        };
        info!("[wifi] state=switching target={:?}", current);
    }
    if crate::storage::request::commit_ready(){
        control::publish(control::State::Stopped,false);
        crate::runtime::sound::clip_clear();
        if controller.super_shutdown_for_reset().is_ok(){
            commit_reset(&mut store).await;
        }else{
            crate::storage::request::fail();
            warn!("[storage] state=failed reason=radio_shutdown");
        }
    }else{drop(controller);}
    crate::storage::request::disable();
}
 
async fn commit_reset(store:&mut Option<crate::storage::SettingsStore>){
    if !crate::runtime::save_safe(){
        crate::storage::request::fail();
        warn!("[storage] state=failed reason=active_reminder_or_peripheral");
        return;
    }
    match crate::storage::request::save_after_shutdown(store){
        Ok(())=>{
            info!("[storage] state=saved_verified reboot=true");
            embassy_time::Timer::after(embassy_time::Duration::from_millis(200)).await;
            esp_hal::system::software_reset();
        },
        Err(_)=>warn!("[storage] state=failed reason=flash_commit"),
    }
}
pub mod control;

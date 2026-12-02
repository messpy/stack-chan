//! Router connection (STA) with DHCP and delayed reconnection.
use embassy_executor::Spawner;
use embassy_net::{Config, Stack, StackResources};
use embassy_time::{Duration, Instant, Timer};
use esp_radio::wifi::{self, Interface, WifiController, sta::StationConfig};
use log::{info,warn};
use stackchan_super_core::network::wifi::{RETRY_MS,DHCP_NOTICE_MS,DHCP_TIMEOUT_MS,DhcpWait};

async fn link(controller: &mut WifiController<'static>) {
    let mut failures=0u8;
    loop {
        info!("[wifi] mode=sta state=associating");
        match embassy_time::with_timeout(Duration::from_secs(20),controller.connect_async()).await {
            Ok(Ok(_)) => {
                failures=0;
                info!("[wifi] mode=sta state=associated");
                let _ = controller.wait_for_disconnect_async().await;
                warn!("[wifi] mode=sta state=disconnected");
            }
            _ => {
                failures+=1;
                warn!("[wifi] mode=sta state=retry reason=connect_failed");
                if failures>=3{return;}
            },
        }
        Timer::after(Duration::from_millis(RETRY_MS)).await;
    }
}

async fn observe(stack: Stack<'_>) {
    let mut previous = None;
    let mut waiting = DhcpWait::default();
    let mut warned = false;
    loop {
        if stack.is_link_up() {
            if let Some(v4) = stack.config_v4() {
                let address = v4.address.address();
                if previous != Some(address) {
                    info!("[wifi] mode=sta state=connected ip={}",address);
                }
                super::control::set_sta_connected(true);
                previous = Some(address);
                let _=waiting.elapsed(Instant::now().as_millis(),true,true);
                warned = false;
            } else {
                super::control::set_sta_connected(false);
                previous = None;
                let now = Instant::now().as_millis();
                let elapsed=waiting.elapsed(now,true,false).unwrap_or(0);
                if elapsed>=DHCP_TIMEOUT_MS {
                    warn!("[wifi] mode=sta state=failed reason=dhcp_timeout");
                    return;
                }
                if !warned && elapsed >= DHCP_NOTICE_MS {
                    warn!("[wifi] mode=sta state=waiting_ip reason=dhcp_pending");
                    warned = true;
                }
            }
        } else {
            super::control::set_sta_connected(false);
            if previous.take().is_some() { info!("[wifi] mode=sta state=offline"); }
            let _=waiting.elapsed(Instant::now().as_millis(),false,false);
            warned = false;
        }
        Timer::after(Duration::from_millis(500)).await;
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Exit { Exhausted, ManualAp, SaveSettings, Failed }

pub async fn run(spawner: Spawner, controller: &mut WifiController<'static>, iface: Interface<'static>, seed:u64, resources:&mut StackResources<3>, ssid:&str, password:&str) -> Exit {
    let cfg = wifi::Config::Station(
        StationConfig::default().with_ssid(ssid).with_password(password.into())
            .with_auth_method(wifi::AuthenticationMethod::Wpa2Personal),
    );
    if controller.set_config(&cfg).is_err() { warn!("[wifi] mode=sta state=failed reason=config"); return Exit::Failed; }
    let (stack, mut task) = embassy_net::new(iface, Config::dhcpv4(Default::default()), resources, seed);
    let _ = spawner;
    // Keep controller ownership in this task instead of transferring it to a detached task.
    use embassy_futures::select::{select3,Either3};
    let outcome=select3(link(controller),embassy_futures::select::select(task.run(),observe(stack)),async {
        loop {
            let r=super::control::wait().await;
            if matches!(r,super::control::Request::StartAp|super::control::Request::SaveSettings){break r;}
        }
    }).await;
    super::control::set_sta_connected(false);
    match outcome {
        Either3::First(_) => Exit::Exhausted,
        Either3::Second(embassy_futures::select::Either::Second(())) => Exit::Exhausted,
        Either3::Third(super::control::Request::StartAp) => Exit::ManualAp,
        Either3::Third(super::control::Request::SaveSettings) => Exit::SaveSettings,
        _ => Exit::Failed,
    }

}

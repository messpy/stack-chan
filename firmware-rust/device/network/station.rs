//! Router connection (STA) with DHCP and delayed reconnection.
use embassy_executor::Spawner;
use embassy_net::{Config, Stack, StackResources};
use embassy_time::{Duration, Instant, Timer};
use esp_radio::wifi::{self, Interface, WifiController, sta::StationConfig};
use log::{info,warn};
use stackchan_super_core::network::wifi::{RETRY_MS,DHCP_NOTICE_MS};
use super::{config};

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
    let mut waiting_since = None;
    let mut warned = false;
    loop {
        if stack.is_link_up() {
            if let Some(v4) = stack.config_v4() {
                let address = v4.address.address();
                if previous != Some(address) {
                    info!("[wifi] mode=sta state=connected ip={}",address);
                }
                previous = Some(address);
                waiting_since = None;
                warned = false;
            } else {
                previous = None;
                let now = Instant::now().as_millis();
                let since = *waiting_since.get_or_insert(now);
                if !warned && now.saturating_sub(since) >= DHCP_NOTICE_MS {
                    warn!("[wifi] mode=sta state=waiting_ip reason=dhcp_pending");
                    warned = true;
                }
            }
        } else {
            if previous.take().is_some() { info!("[wifi] mode=sta state=offline"); }
            waiting_since = None;
            warned = false;
        }
        Timer::after(Duration::from_millis(500)).await;
    }
}

pub async fn run(spawner: Spawner, controller: &mut WifiController<'static>, iface: Interface<'static>, seed:u64, resources:&mut StackResources<3>) -> bool {
    let cfg = wifi::Config::Station(
        StationConfig::default().with_ssid(config::SSID).with_password(config::PASSWORD.into())
            .with_auth_method(wifi::AuthenticationMethod::Wpa2Personal),
    );
    if controller.set_config(&cfg).is_err() { warn!("[wifi] mode=sta state=failed reason=config"); return false; }
    let (stack, mut task) = embassy_net::new(iface, Config::dhcpv4(Default::default()), resources, seed);
    let _ = spawner;
    // Keep controller ownership in this task instead of transferring it to a detached task.
    use embassy_futures::select::{select3,Either3};
    let outcome=select3(link(controller),embassy_futures::join::join(task.run(),observe(stack)),async {
        loop {
            if super::control::wait().await == super::control::Request::StartAp { break super::control::Request::StartAp; }
        }
    }).await;
    match outcome {
        Either3::First(_) => warn!("[wifi] state=transition_requested reason=association_failed"),
        Either3::Third(super::control::Request::StartAp) => info!("[wifi] state=transition_requested target=ap"),
        _ => warn!("[wifi] state=transition_requested reason=other"),
    }
    // Scoped runner and link futures are dropped before returning.
    // esp-radio 0.18 stops and restarts the radio inside set_config on mode changes.
    // Returning true only means the session ended; it does NOT authorize flash writes.
    true

}

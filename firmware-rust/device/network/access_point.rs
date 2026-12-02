//! Local-only WPA2 access point, one client; no Internet sharing; authenticated local web UI.
use embassy_executor::Spawner;
use embassy_net::{Config, Ipv4Cidr, StackResources, StaticConfigV4};
use esp_radio::wifi::{self, Interface, WifiController, ap::AccessPointConfig};
use log::{info,warn};
use super::{config,dhcp};

pub async fn run(spawner:Spawner, controller:&mut WifiController<'static>, iface:Interface<'static>,seed:u64, resources:&mut StackResources<3>) -> bool {
    let cfg = wifi::Config::AccessPoint(
        AccessPointConfig::default().with_ssid(config::SSID)
            .with_password(config::PASSWORD.into())
            .with_auth_method(wifi::AuthenticationMethod::Wpa2Personal)
            .with_channel(6).with_max_connections(1),
    );
    if controller.set_config(&cfg).is_err() { warn!("[wifi] mode=ap state=failed reason=config"); return false; }
    let net = Config::ipv4_static(StaticConfigV4 {
        address:Ipv4Cidr::new(dhcp::AP_ADDR,24),
        gateway:None,
        dns_servers:Default::default(),
    });
    let (stack,mut task)=embassy_net::new(iface,net,resources,seed);
    let _ = spawner;
    let services=async {
        if config::WEB_TOKEN.is_empty(){
            dhcp::dhcp_server(stack).await;
        }else{
            embassy_futures::join::join(dhcp::dhcp_server(stack),super::web::serve(stack)).await;
        }
    };
    let stop=async {
        loop {
            if super::control::wait().await==super::control::Request::StopAp{return;}
        }
    };
    embassy_futures::select::select3(task.run(),services,stop).await;
    info!("[wifi] mode=ap state=services_stopped");
    // Stop the radio only after DHCP, HTTP and runner futures have been dropped.
    if controller.stop_async().await.is_err() {
        warn!("[wifi] mode=ap state=failed reason=radio_stop");
        return false;
    }
    true
}

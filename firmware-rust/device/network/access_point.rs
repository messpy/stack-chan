//! Local-only WPA2 access point, one client; no Internet sharing; authenticated local web UI.
use embassy_executor::Spawner;
use embassy_net::{Config, Ipv4Cidr, StackResources, StaticConfigV4};
use embassy_time::{Duration,Timer};
use esp_radio::wifi::{self, Interface, WifiController, ap::AccessPointConfig};
use log::{info,warn};
use super::{config,dhcp,RESOURCES};

pub async fn run(spawner:Spawner, mut controller:WifiController<'static>, iface:Interface<'static>,seed:u64) {
    let cfg = wifi::Config::AccessPoint(
        AccessPointConfig::default().with_ssid(config::SSID)
            .with_password(config::PASSWORD.into())
            .with_auth_method(wifi::AuthenticationMethod::Wpa2Personal)
            .with_channel(6).with_max_connections(1),
    );
    if controller.set_config(&cfg).is_err() { warn!("[wifi] mode=ap state=failed reason=config"); return; }
    let net = Config::ipv4_static(StaticConfigV4 {
        address:Ipv4Cidr::new(dhcp::AP_ADDR,24),
        gateway:None,
        dns_servers:Default::default(),
    });
    let (stack,mut task)=embassy_net::new(iface,net,RESOURCES.init(StackResources::new()),seed);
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
    // Controller drops only after scoped socket futures have been dropped.
}

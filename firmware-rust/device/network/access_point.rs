//! Local-only WPA2 access point, one client; no Internet sharing; authenticated local web UI.
use embassy_executor::Spawner;
use embassy_net::{Config, Ipv4Cidr, StackResources, StaticConfigV4};
use embassy_time::{Duration,Timer};
use esp_radio::wifi::{self, Interface, WifiController, ap::AccessPointConfig};
use log::{info,warn};
use super::{config,dhcp,RESOURCES,runner};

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
    let (stack,task)=embassy_net::new(iface,net,RESOURCES.init(StackResources::new()),seed);
    spawner.spawn(runner(task).unwrap());
    spawner.spawn(dhcp::dhcp_server(stack).unwrap());
    if !config::WEB_TOKEN.is_empty() { spawner.spawn(super::web::serve(stack).unwrap()); }
    let _controller=controller;
    let mut was_up=false;
    loop {
        let up=stack.is_link_up();
        if up!=was_up {
            info!("[wifi] mode=ap state={} ip={}",if up {"link_up"}else{"link_down"},dhcp::AP_ADDR);
            was_up=up;
        }
        Timer::after(Duration::from_secs(1)).await;
    }
}

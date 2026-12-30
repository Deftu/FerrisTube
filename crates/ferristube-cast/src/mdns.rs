use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::thread;

use anyhow::Result;
use mdns_sd::{IfKind, ResolvedService, ServiceDaemon, ServiceEvent};

use crate::finder::{Door, Finder, Found, Hear, Sighting};
use crate::ssdp::is_home;

const SERVICE: &str = "_googlecast._tcp.local.";
// In what a device says it can do. Speakers don't have it, and can't open YouTube.
const HAS_PICTURE: u32 = 1;

// Finds Chromecasts and TVs with Google Cast by multicast DNS, which stays within the network. Only asks, and never
// says anything about this computer.
pub struct Mdns;

struct Browsing(ServiceDaemon);

impl Finder for Mdns {
    fn search(&self, hear: Hear) -> Result<Box<dyn Send + Sync>> {
        let daemon = ServiceDaemon::new()?;
        daemon.disable_interface(vec![IfKind::LoopbackV4, IfKind::LoopbackV6])?;
        let events = daemon.browse(SERVICE)?;
        let browsing = Browsing(daemon);
        thread::Builder::new().name("TVs nearby".into()).spawn(move || {
            for event in events {
                match event {
                    ServiceEvent::ServiceResolved(service) => {
                        if let Some(found) = read(&service) {
                            hear(Sighting::Found(found));
                        }
                    }
                    ServiceEvent::ServiceRemoved(_, name) => hear(Sighting::Gone(name)),
                    _ => {}
                }
            }
        })?;
        Ok(Box::new(browsing))
    }
}

impl Drop for Browsing {
    fn drop(&mut self) {
        let _ = self.0.stop_browse(SERVICE);
        let _ = self.0.shutdown();
    }
}

// Anyone in the network can announce any address. One that a device gave itself is the last choice, because it often
// has a real one too.
fn address_of(addresses: impl Iterator<Item = Ipv4Addr>) -> Option<Ipv4Addr> {
    addresses.filter(is_home).min_by_key(|ip| (ip.is_link_local(), *ip))
}

fn read(service: &ResolvedService) -> Option<Found> {
    let abilities = service.get_property_val_str("ca").and_then(|abilities| abilities.parse::<u32>().ok());
    if abilities.is_some_and(|abilities| abilities & HAS_PICTURE == 0) {
        return None;
    }
    // An IPv6 address of the local network only works together with the name of the network card.
    let addresses = service.get_addresses().iter().filter_map(|address| match address.to_ip_addr() {
        IpAddr::V4(ip) => Some(ip),
        IpAddr::V6(_) => None,
    });
    let address = address_of(addresses)?;
    let said = |key| service.get_property_val_str(key).filter(|value| !value.is_empty());
    Some(Found {
        key: service.get_fullname().to_owned(),
        name: said("fn").or(said("md")).unwrap_or("Chromecast").to_owned(),
        door: Door::Chromecast(SocketAddr::from((address, service.get_port()))),
        screen: None,
    })
}

use std::net::SocketAddr;
use std::thread;

use anyhow::Result;
use futures::channel::mpsc::{UnboundedReceiver, unbounded};
use mdns_sd::{IfKind, ServiceDaemon, ServiceEvent, ServiceInfo};

use crate::{Hear, Heard, Neighbour, Notice, random_name};

// Whether the person has refused to let the app look for devices, and each time that changes. Nobody asks them here.
pub fn refusals() -> UnboundedReceiver<bool> {
    unbounded().1
}

// Says the notice and listens until it's dropped.
pub struct Nearby {
    daemon: ServiceDaemon,
    name: Option<String>,
}

// `service` is like "_name._udp".
pub fn join(service: &str, notice: Option<Notice>, hear: Hear) -> Result<Nearby> {
    let service = format!("{service}.local.");
    let daemon = ServiceDaemon::new()?;
    daemon.disable_interface(vec![IfKind::LoopbackV4, IfKind::LoopbackV6])?;
    let mut nearby = Nearby { name: None, daemon };
    let events = nearby.daemon.browse(&service)?;
    if let Some(notice) = notice {
        let name = random_name();
        let host = format!("{name}.local.");
        let info = ServiceInfo::new(&service, &name, &host, "", notice.port, &notice.facts[..])?;
        let info = info.enable_addr_auto();
        nearby.name = Some(info.get_fullname().to_owned());
        nearby.daemon.register(info)?;
    }
    thread::Builder::new().name("nearby devices".into()).spawn(move || {
        for event in events {
            match event {
                ServiceEvent::ServiceResolved(service) => {
                    let port = service.get_port();
                    let addresses = service.get_addresses().iter();
                    let facts = service.get_properties().iter();
                    hear(Heard::Notice(Neighbour {
                        name: service.get_fullname().to_owned(),
                        addresses: addresses.map(|ip| SocketAddr::new(ip.to_ip_addr(), port)).collect(),
                        facts: facts.map(|fact| (fact.key().to_owned(), fact.val_str().to_owned())).collect(),
                    }));
                }
                ServiceEvent::ServiceRemoved(_, name) => hear(Heard::Gone(name)),
                _ => {}
            }
        }
    })?;
    Ok(nearby)
}

impl Drop for Nearby {
    fn drop(&mut self) {
        // Takes the notice back, so that the others don't have to wait until it's too old.
        if let Some(name) = &self.name {
            let _ = self.daemon.unregister(name);
        }
        let _ = self.daemon.shutdown();
    }
}

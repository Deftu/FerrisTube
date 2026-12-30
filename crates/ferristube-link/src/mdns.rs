use std::collections::HashMap;
use std::net::SocketAddr;
use std::thread;

use anyhow::Result;
use mdns_sd::{IfKind, ServiceDaemon, ServiceEvent, ServiceInfo};

use crate::neighbourhood::{Hear, Heard, Neighbour, Neighbourhood, Notice};

const SERVICE: &str = "_ferristube._udp.local.";

// Multicast DNS, which stays within the network.
pub struct Mdns;

struct Presence {
    daemon: ServiceDaemon,
    name: String,
}

impl Neighbourhood for Mdns {
    fn join(&self, notice: Notice, hear: Hear) -> Result<Box<dyn Send + Sync>> {
        let daemon = ServiceDaemon::new()?;
        daemon.disable_interface(vec![IfKind::LoopbackV4, IfKind::LoopbackV6])?;
        // It also stands where the computer's name usually does.
        let name = format!("{:016x}", rand::random::<u64>());
        let host = format!("{name}.local.");
        let service = ServiceInfo::new(SERVICE, &name, &host, "", notice.port, &notice.facts[..])?.enable_addr_auto();
        let presence = Presence { name: service.get_fullname().to_owned(), daemon };
        let events = presence.daemon.browse(SERVICE)?;
        presence.daemon.register(service)?;
        thread::Builder::new().name("nearby devices".into()).spawn(move || {
            for event in events {
                match event {
                    ServiceEvent::ServiceResolved(service) => {
                        let port = service.get_port();
                        let addresses = service.get_addresses().iter();
                        let facts = service.get_properties().iter();
                        let facts: HashMap<_, _> =
                            facts.map(|fact| (fact.key().to_owned(), fact.val_str().to_owned())).collect();
                        hear(Heard::Notice(Neighbour {
                            name: service.get_fullname().to_owned(),
                            addresses: addresses.map(|ip| SocketAddr::new(ip.to_ip_addr(), port)).collect(),
                            facts,
                        }));
                    }
                    ServiceEvent::ServiceRemoved(_, name) => hear(Heard::Gone(name)),
                    _ => {}
                }
            }
        })?;
        Ok(Box::new(presence))
    }
}

impl Drop for Presence {
    fn drop(&mut self) {
        // Takes the notice back, so that the others don't have to wait until it's too old.
        let _ = self.daemon.unregister(&self.name);
        let _ = self.daemon.shutdown();
    }
}

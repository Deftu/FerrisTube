use anyhow::Result;
use ferristube_nearby_sys::{Heard as Said, Notice as Words, join};

use crate::neighbourhood::{Hear, Heard, Neighbour, Neighbourhood, Notice};

const SERVICE: &str = "_ferristube._udp";

// Multicast DNS, which stays within the network.
pub struct Mdns;

impl Neighbourhood for Mdns {
    fn join(&self, notice: Option<Notice>, hear: Hear) -> Result<Box<dyn Send + Sync>> {
        let notice = notice.map(|Notice { port, facts }| Words { port, facts });
        let pass_on = move |said| {
            hear(match said {
                Said::Notice(said) => {
                    Heard::Notice(Neighbour { name: said.name, addresses: said.addresses, facts: said.facts })
                }
                Said::Gone(name) => Heard::Gone(name),
            });
        };
        Ok(Box::new(join(SERVICE, notice, Box::new(pass_on))?))
    }
}

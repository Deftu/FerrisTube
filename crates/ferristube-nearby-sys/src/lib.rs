#[cfg(not(target_os = "ios"))]
mod elsewhere;
#[cfg(target_os = "ios")]
mod ios;

use std::collections::HashMap;
use std::net::SocketAddr;

#[cfg(not(target_os = "ios"))]
pub use elsewhere::{Nearby, join, refusals};
#[cfg(target_os = "ios")]
pub use ios::{Nearby, join, refusals};

// What this device says. Everyone on the network can read it.
pub struct Notice {
    pub port: u16,
    // A key with its value has at most 250 letters.
    pub facts: Vec<(&'static str, String)>,
}

pub enum Heard {
    Notice(Neighbour),
    // The name of one that is gone.
    Gone(String),
}

pub struct Neighbour {
    pub name: String,
    pub addresses: Vec<SocketAddr>,
    pub facts: HashMap<String, String>,
}

pub type Hear = Box<dyn Fn(Heard) + Send>;

// Stands where the name of the device usually does.
fn random_name() -> String {
    format!("{:016x}", rand::random::<u64>())
}

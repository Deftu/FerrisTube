use std::collections::HashMap;
use std::net::SocketAddr;

use anyhow::Result;

// What a device says on its own network. Everyone there can read it.
pub struct Notice {
    pub port: u16,
    // In what order doesn't matter. The keys are short, and a key with its value has at most 250 letters.
    pub facts: Vec<(&'static str, String)>,
}

pub enum Heard {
    Notice(Neighbour),
    // The name of one that is gone.
    Gone(String),
}

pub struct Neighbour {
    // Only good for telling its notices from those of others. A new one for every notice.
    pub name: String,
    pub addresses: Vec<SocketAddr>,
    pub facts: HashMap<String, String>,
}

pub type Hear = Box<dyn Fn(Heard) + Send>;

// The other devices on the same network.
pub trait Neighbourhood: Send + Sync + 'static {
    // Says the notice, if there is one, and passes on what others say, until the answer is dropped. This device's own
    // notices may be among them.
    fn join(&self, notice: Option<Notice>, hear: Hear) -> Result<Box<dyn Send + Sync>>;
}

use std::net::{IpAddr, SocketAddr};
use std::sync::Arc;

use anyhow::Result;
use url::{Host, Url};

use crate::screen::ScreenId;

// How a TV on the network is asked to open YouTube.
#[derive(Clone, Debug, PartialEq)]
pub enum Door {
    Chromecast(SocketAddr),
    // The address of its YouTube app.
    Dial(Url),
}

impl Door {
    pub(crate) fn ip(&self) -> Option<IpAddr> {
        match self {
            Self::Chromecast(address) => Some(address.ip()),
            Self::Dial(url) => match url.host()? {
                Host::Ipv4(ip) => Some(ip.into()),
                Host::Ipv6(ip) => Some(ip.into()),
                Host::Domain(_) => None,
            },
        }
    }
}

#[derive(Clone, Debug)]
pub struct Found {
    // The same whenever it's found.
    pub key: String,
    pub name: String,
    pub door: Door,
    // Some say it while YouTube is open there.
    pub screen: Option<ScreenId>,
}

pub enum Sighting {
    Found(Found),
    // The key of one that is gone.
    Gone(String),
}

pub type Hear = Arc<dyn Fn(Sighting) + Send + Sync>;

// Looks for TVs on the network until the answer is dropped. Called on tokio.
pub trait Finder: Send + Sync + 'static {
    fn search(&self, hear: Hear) -> Result<Box<dyn Send + Sync>>;
}

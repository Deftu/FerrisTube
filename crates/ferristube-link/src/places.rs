use std::net::SocketAddr;

use anyhow::Result;
use iroh::EndpointId;
use serde::{Deserialize, Serialize};

use crate::code::MAX_ADDRESSES;
use crate::store::Store;

const PLACES: &str = "device link places";
const MAX_PLACES: usize = 8;
// So many are called at once.
const MOST_CALLED: usize = 8;

// The part of this device's own address that all devices in a home network share.
pub type Network = [u8; 3];

// Where the paired devices were on each network, so that coming home doesn't begin with a search. It's kept apart from
// the list of paired devices, which is only written when it has to be.
#[derive(Default, Serialize, Deserialize)]
pub struct Places {
    // The newest first.
    list: Vec<Place>,
}

#[derive(Serialize, Deserialize)]
struct Place {
    network: Network,
    devices: Vec<Known>,
}

#[derive(Serialize, Deserialize)]
struct Known {
    id: EndpointId,
    // The newest first.
    addresses: Vec<SocketAddr>,
}

impl Places {
    // Losing them only means a search, so nothing about them is worth an error.
    pub fn load(store: &dyn Store) -> Self {
        let saved = store.load(PLACES).unwrap_or_else(|error| {
            log::warn!("the addresses of paired devices can't be read: {error:#}");
            None
        });
        saved.and_then(|saved| serde_json::from_slice(&saved).ok()).unwrap_or_default()
    }

    pub fn to_bytes(&self) -> Result<Vec<u8>> {
        Ok(serde_json::to_vec(self)?)
    }

    pub fn save(store: &dyn Store, bytes: &[u8]) -> Result<()> {
        store.save(PLACES, bytes)
    }

    pub fn delete(store: &dyn Store) -> Result<()> {
        store.delete(PLACES)
    }

    // All that is known about where a device is. Those on this network come first, but the others are called too: two
    // networks can lead to each other.
    pub fn of(
        &self,
        id: EndpointId,
        here: Option<Network>,
        heard: &[SocketAddr],
        paired_at: &[SocketAddr],
    ) -> Vec<SocketAddr> {
        let of = |place: &Place| place.devices.iter().find(|known| known.id == id).map(|known| known.addresses.clone());
        let (near, far): (Vec<_>, Vec<_>) = self.list.iter().partition(|place| Some(place.network) == here);
        let mut addresses: Vec<SocketAddr> = Vec::with_capacity(MOST_CALLED);
        let kept = near.into_iter().chain(far).filter_map(of).flatten();
        for address in heard.iter().copied().chain(kept).chain(paired_at.iter().copied()) {
            if addresses.len() < MOST_CALLED && !addresses.contains(&address) {
                addresses.push(address);
            }
        }
        addresses
    }

    // Returns whether that's news.
    pub fn note(&mut self, id: EndpointId, here: Network, address: SocketAddr) -> bool {
        let place = match self.list.iter().position(|place| place.network == here) {
            Some(at) => self.list.remove(at),
            None => Place { network: here, devices: Vec::new() },
        };
        self.list.insert(0, place);
        self.list.truncate(MAX_PLACES);
        let devices = &mut self.list[0].devices;
        let at = devices.iter().position(|known| known.id == id).unwrap_or_else(|| {
            devices.push(Known { id, addresses: Vec::new() });
            devices.len() - 1
        });
        let addresses = &mut devices[at].addresses;
        if addresses.first() == Some(&address) {
            return false;
        }
        addresses.retain(|known| *known != address);
        addresses.insert(0, address);
        addresses.truncate(MAX_ADDRESSES);
        true
    }

    // Returns whether there was anything to forget.
    pub fn forget(&mut self, id: EndpointId) -> bool {
        let mut has_known = false;
        for place in &mut self.list {
            let before = place.devices.len();
            place.devices.retain(|known| known.id != id);
            has_known |= place.devices.len() != before;
        }
        self.list.retain(|place| !place.devices.is_empty());
        has_known
    }
}

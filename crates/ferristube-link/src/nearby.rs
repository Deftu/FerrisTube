use std::net::SocketAddr;
use std::sync::Arc;

use iroh::EndpointId;
use rand::random_range;

use crate::device::{DeviceId, clean_name};
use crate::neighbourhood::Neighbour;

const NAME: &str = "n";
const KEY: &str = "k";
// More than any home has. Whoever sends more only wants to fill the screen.
pub const MAX_NEARBY: usize = 24;

const COLORS: [&str; 24] = [
    "Amber", "Black", "Blue", "Bronze", "Copper", "Coral", "Cream", "Crimson", "Golden", "Green", "Grey", "Indigo",
    "Ivory", "Lilac", "Mint", "Olive", "Orange", "Pink", "Purple", "Red", "Silver", "Teal", "White", "Yellow",
];
const ANIMALS: [&str; 32] = [
    "Badger", "Bear", "Beaver", "Bison", "Cat", "Crane", "Deer", "Dolphin", "Eagle", "Falcon", "Fox", "Frog", "Goose",
    "Hare", "Hedgehog", "Heron", "Horse", "Koala", "Lion", "Lynx", "Mole", "Moose", "Otter", "Owl", "Panda", "Puffin",
    "Raven", "Seal", "Swan", "Tiger", "Whale", "Wolf",
];

// Another device whose pairing window is open too.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Nearby {
    // Only as long as its window is open.
    pub id: DeviceId,
    pub name: Arc<str>,
}

pub struct Found {
    // What its notice is called.
    pub notice: String,
    pub device: Nearby,
    pub addresses: Vec<SocketAddr>,
}

pub fn facts(name: &str, key: EndpointId) -> Vec<(&'static str, String)> {
    vec![(NAME, name.to_owned()), (KEY, key.to_string())]
}

pub fn read(neighbour: Neighbour) -> Option<Found> {
    let key: EndpointId = neighbour.facts.get(KEY)?.parse().ok()?;
    let name = clean_name(neighbour.facts.get(NAME)?).into();
    Some(Found { notice: neighbour.name, device: Nearby { id: DeviceId(key), name }, addresses: neighbour.addresses })
}

// Stands for the device until the person has picked it.
pub fn random_name() -> String {
    format!("{} {}", COLORS[random_range(..COLORS.len())], ANIMALS[random_range(..ANIMALS.len())])
}

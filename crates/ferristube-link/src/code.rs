use std::fmt::{self, Debug, Formatter};
use std::net::{IpAddr, SocketAddr};

use blake3::{derive_key, hash};
use data_encoding::BASE32_NOPAD;
use iroh::{EndpointId, SecretKey};

// Written small, because Android only hands an address to the app that asked for exactly these letters.
const ADDRESS: &str = "ferristube://pair/";
const MAX_TEXT: usize = 400;
const GROUP: usize = 4;
pub const SECRET: usize = 10;
pub const MAX_ADDRESSES: usize = 4;

// What one device shows and the other scans or types. It leads to an identity that the device only has while it shows
// the code, so it says nothing about the device itself.
#[derive(Clone, PartialEq, Eq)]
pub struct PairingCode {
    pub(crate) secret: [u8; SECRET],
    pub(crate) addresses: Vec<SocketAddr>,
}

impl PairingCode {
    // Takes both forms, however the person wrote it.
    pub fn parse(text: &str) -> Option<Self> {
        let text = text.trim();
        if text.len() > MAX_TEXT {
            return None;
        }
        let start = text.get(..ADDRESS.len()).filter(|start| start.eq_ignore_ascii_case(ADDRESS));
        let letters: String = text[start.map_or(0, str::len)..]
            .chars()
            .filter(|letter| !letter.is_whitespace() && *letter != '-')
            // Base 32 has none of these digits, so they can only be letters that look like them.
            .map(|letter| match letter.to_ascii_uppercase() {
                '0' => 'O',
                '1' => 'I',
                '8' => 'B',
                letter => letter,
            })
            .collect();
        let bytes = BASE32_NOPAD.decode(letters.as_bytes()).ok()?;
        let (&check, bytes) = bytes.split_last()?;
        if check != checksum(bytes) {
            return None;
        }
        let (secret, mut rest) = bytes.split_first_chunk::<SECRET>()?;
        let mut addresses = Vec::new();
        while !rest.is_empty() {
            let (address, after) = read_address(rest)?;
            // Only the shower's own network, so a code can't send this device anywhere else.
            if !is_local(address.ip()) || addresses.len() == MAX_ADDRESSES {
                return None;
            }
            addresses.push(address);
            rest = after;
        }
        Some(Self { secret: *secret, addresses })
    }

    // For a QR code.
    pub fn address(&self) -> String {
        format!("{ADDRESS}{}", self.encode(&self.addresses))
    }

    // As short as it gets, with only the address that most likely works.
    pub fn typed(&self) -> String {
        let letters = self.encode(self.addresses.get(..1).unwrap_or_default());
        let mut text = String::with_capacity(letters.len() + letters.len() / GROUP);
        for (place, letter) in letters.chars().enumerate() {
            if place > 0 && place % GROUP == 0 {
                text.push('-');
            }
            text.push(letter);
        }
        text
    }

    pub(crate) fn key(&self) -> SecretKey {
        SecretKey::from_bytes(&derive_key("ferristube link 1 pairing device", &self.secret))
    }

    pub(crate) fn id(&self) -> EndpointId {
        self.key().public()
    }

    fn encode(&self, addresses: &[SocketAddr]) -> String {
        let mut bytes = self.secret.to_vec();
        for address in addresses {
            // The two kinds are told apart by the first byte, which is 10, 127, 169, 172 or 192 for IPv4.
            match address.ip() {
                IpAddr::V4(ip) => bytes.extend(ip.octets()),
                IpAddr::V6(ip) => {
                    bytes.push(6);
                    bytes.extend(ip.octets());
                }
            }
            bytes.extend(address.port().to_be_bytes());
        }
        bytes.push(checksum(&bytes));
        BASE32_NOPAD.encode(&bytes)
    }
}

// The secret must not end up in a log.
impl Debug for PairingCode {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        write!(f, "PairingCode({})", self.id().fmt_short())
    }
}

// Finds a letter that was typed wrong before anything is sent.
fn checksum(bytes: &[u8]) -> u8 {
    hash(bytes).as_bytes()[0]
}

fn read_address(bytes: &[u8]) -> Option<(SocketAddr, &[u8])> {
    let (ip, rest) = match bytes {
        [6, rest @ ..] => rest.split_first_chunk::<16>().map(|(ip, rest)| (IpAddr::from(*ip), rest))?,
        _ => bytes.split_first_chunk::<4>().map(|(ip, rest)| (IpAddr::from(*ip), rest))?,
    };
    let (port, rest) = rest.split_first_chunk::<2>()?;
    Some((SocketAddr::new(ip, u16::from_be_bytes(*port)), rest))
}

pub fn is_local(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(ip) => ip.is_private() || ip.is_link_local() || ip.is_loopback(),
        // A link-local one means nothing without the number of the network card.
        IpAddr::V6(ip) => ip.is_unique_local() || ip.is_loopback(),
    }
}

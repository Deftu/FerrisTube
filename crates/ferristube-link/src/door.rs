use std::collections::VecDeque;

use blake3::{derive_key, keyed_hash};
use iroh::EndpointId;
use iroh::endpoint::Incoming;
use parking_lot::Mutex;

use crate::wire::unix_millis;

const ROUND: usize = 16;
const TIME: usize = 8;
const MARK: usize = 16;
const TICKET: usize = ROUND + TIME + MARK;
// A ticket that never got here is still good for whoever wrote it down, so it ends soon. The caller knows how far apart
// the two clocks are.
const LIFE: u64 = 10 * 60 * 1000;
const MAX_USED: usize = 256;

type Secret = [u8; 32];

// Who may call this device. Whoever is let in is told its key first, by which a stranger could follow it from one
// network to the next. So a caller has to show a ticket that only a paired device can write, and nobody else gets any
// answer.
#[derive(Default)]
pub struct Door {
    guests: Mutex<Guests>,
}

#[derive(Default)]
struct Guests {
    own: Option<EndpointId>,
    known: Vec<(EndpointId, Secret)>,
    // Each ticket is good for one call. The newest last.
    used: VecDeque<[u8; ROUND]>,
}

impl Door {
    pub fn admit(&self, own: EndpointId, known: Vec<(EndpointId, Secret)>) {
        let mut guests = self.guests.lock();
        guests.own = Some(own);
        guests.known = known;
    }

    pub fn lets_in(&self, incoming: &Incoming) -> bool {
        if self.guests.lock().known.is_empty() {
            return false;
        }
        let Some(shown) = incoming.decrypt().and_then(|hello| hello.alpns()) else { return false };
        shown.flatten().any(|ticket| self.takes(&ticket))
    }

    fn takes(&self, ticket: &[u8]) -> bool {
        let Ok(ticket): Result<&[u8; TICKET], _> = ticket.try_into() else { return false };
        let (round, rest) = ticket.split_first_chunk::<ROUND>().expect("a ticket begins with its round");
        let (time, mark) = rest.split_first_chunk::<TIME>().expect("then comes the time");
        if u64::from_be_bytes(*time).abs_diff(unix_millis()) > LIFE {
            return false;
        }
        let mut guests = self.guests.lock();
        let Some(own) = guests.own else { return false };
        let is_known = guests.known.iter().any(|(caller, secret)| sign(secret, round, time, *caller, own) == *mark);
        if !is_known || guests.used.contains(round) {
            return false;
        }
        if guests.used.len() == MAX_USED {
            guests.used.pop_front();
        }
        guests.used.push_back(*round);
        true
    }
}

// `clock` is how far the other device's is ahead, in milliseconds.
pub fn ticket(secret: &Secret, caller: EndpointId, called: EndpointId, clock: i64) -> Vec<u8> {
    let time = unix_millis().saturating_add_signed(clock).to_be_bytes();
    let round = rand::random::<[u8; ROUND]>();
    [&round[..], &time, &sign(secret, &round, &time, caller, called)].concat()
}

fn sign(secret: &Secret, round: &[u8; ROUND], time: &[u8; TIME], caller: EndpointId, called: EndpointId) -> [u8; MARK] {
    let parts = [&round[..], time, caller.as_bytes(), called.as_bytes()].concat();
    let hash = keyed_hash(&derive_key("ferristube link 1 ticket", secret), &parts);
    *hash.as_bytes().first_chunk().expect("a hash has 32 bytes")
}

use std::net::SocketAddr;
use std::sync::Arc;
use std::time::{Duration, UNIX_EPOCH};

use iroh::endpoint::Connection;
use rand::random_range;
use tokio::task::AbortHandle;
use tokio::time::Instant;

use crate::device::{Device, DeviceId, Status};
use crate::playback::{Playback, Queue};
use crate::rate::Rate;
use crate::session::Outbox;
use crate::store::SavedDevice;

const NEW_CALL: Duration = Duration::from_secs(1);
const LONGEST_WAIT: Duration = Duration::from_secs(300);
// Each one makes this device load a video. So many in a second, and at once.
const OFFERS: (f32, f32) = (0.5, 5.0);
const LONGEST_WAIT_ALONE: Duration = Duration::from_secs(5);
const WAITS_UNSEEN: (Duration, Duration) = (Duration::from_secs(120), Duration::from_secs(60 * 60));
// So often may a notice end a call that has just begun. Anybody can send those.
const MOST_INTERRUPTED: u8 = 3;
const INTERRUPTED_IN: Duration = Duration::from_secs(10);

// How often a device that doesn't answer is called again.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Pace {
    // It calls as soon as it's back.
    Together,
    // It never calls, and somebody is waiting for it.
    Alone,
    // It never calls, and nobody is waiting. It has been looked for since then.
    Unseen(Instant),
}

pub struct Active {
    // Tells apart what an earlier connection to the same device still says.
    pub number: u64,
    pub turn: u64,
    pub since: Instant,
    pub connection: Connection,
    pub outbox: Arc<Outbox>,
}

// A paired device.
pub struct Peer {
    pub saved: SavedDevice,
    pub name: Arc<str>,
    pub status: Status,
    pub active: Option<Active>,
    pub playback: Option<Playback>,
    pub queue: Arc<Queue>,
    // Where its marks say that it is. Anybody can repeat those, so it isn't kept before it was met there.
    pub heard: Vec<SocketAddr>,
    pub call: Option<AbortHandle>,
    pub called_at: Instant,
    pub next_call: Option<Instant>,
    pub offers: Rate,
    pub renamed: Option<Instant>,
    failures: u32,
    interrupted: u8,
    interrupted_since: Instant,
}

impl Peer {
    pub fn new(saved: SavedDevice, first_call: Duration) -> Self {
        Self {
            name: saved.name.as_str().into(),
            saved,
            status: Status::default(),
            active: None,
            playback: None,
            queue: Arc::default(),
            heard: Vec::new(),
            call: None,
            called_at: Instant::now(),
            next_call: Some(Instant::now() + first_call),
            offers: Rate::new(OFFERS.0, OFFERS.1),
            renamed: None,
            failures: 0,
            interrupted: 0,
            interrupted_since: Instant::now(),
        }
    }

    pub fn device(&self) -> Device {
        Device {
            id: DeviceId(self.saved.id),
            name: self.name.clone(),
            status: self.status,
            abilities: self.saved.abilities,
            playback: self.playback.clone(),
            queue: self.queue.clone(),
            last_seen: UNIX_EPOCH + Duration::from_secs(self.saved.seen),
        }
    }

    // Whether calling it makes sense. One that was never connected hasn't said yet.
    pub fn answers(&self) -> bool {
        self.saved.abilities.is_none_or(|abilities| abilities.answers)
    }

    // Whether a call that is on its way goes there, and hasn't waited for long.
    pub fn is_calling(&self, addresses: &[SocketAddr]) -> bool {
        let is_new = self.called_at.elapsed() < NEW_CALL;
        self.call.is_some() && is_new && addresses.iter().all(|address| self.heard.contains(address))
    }

    pub fn may_interrupt(&mut self) -> bool {
        if self.interrupted_since.elapsed() > INTERRUPTED_IN {
            (self.interrupted, self.interrupted_since) = (0, Instant::now());
        }
        self.interrupted = self.interrupted.saturating_add(1);
        self.interrupted <= MOST_INTERRUPTED || self.called_at.elapsed() >= NEW_CALL
    }

    // Every other call goes by this device's own clock, as one of the two may have been set right since.
    pub fn clock(&self) -> i64 {
        if self.failures.is_multiple_of(2) { self.saved.clock } else { 0 }
    }

    pub fn stop_calling(&mut self) {
        if let Some(call) = self.call.take() {
            call.abort();
        }
    }

    pub fn on_away(&mut self, status: Status) {
        self.active = None;
        self.status = status;
        self.playback = None;
        self.queue = Arc::default();
    }

    pub fn call_in(&mut self, wait: Duration) {
        self.next_call = Some(Instant::now() + wait);
    }

    pub fn call_later(&mut self, pace: Pace) {
        let doubled = Duration::from_secs(1 << self.failures.min(9));
        let wait = match pace {
            Pace::Together => doubled.min(LONGEST_WAIT),
            Pace::Alone => doubled.min(LONGEST_WAIT_ALONE),
            Pace::Unseen(since) => since.elapsed().clamp(WAITS_UNSEEN.0, WAITS_UNSEEN.1),
        };
        self.failures += 1;
        self.call_in(wait.mul_f32(random_range(0.8..1.2)));
    }

    pub fn call_soon(&mut self, is_alone: bool) {
        self.failures = 0;
        // Both sides notice a lost connection at once and shouldn't both call.
        let wait = if is_alone { 0 } else { random_range(50..600) };
        self.call_in(Duration::from_millis(wait));
    }
}

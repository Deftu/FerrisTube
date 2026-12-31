use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

use iroh::endpoint::Connection;
use rand::random_range;
use tokio::task::AbortHandle;
use tokio::time::Instant;

use crate::device::{Device, DeviceId, Status};
use crate::playback::{Playback, Queue};
use crate::session::Outbox;
use crate::store::SavedDevice;

const NEW_CALL: Duration = Duration::from_secs(1);
const LONGEST_WAIT: Duration = Duration::from_secs(300);
// Only while somebody looks at the app.
const LONGEST_WAIT_ALONE: Duration = Duration::from_secs(5);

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
    failures: u32,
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
            failures: 0,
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

    // The other device calls as soon as it's back, so this one can slow down a lot. Unless nobody else calls.
    pub fn call_later(&mut self, is_alone: bool) {
        let longest = if is_alone { LONGEST_WAIT_ALONE } else { LONGEST_WAIT };
        let wait = Duration::from_secs(1 << self.failures.min(9)).min(longest);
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

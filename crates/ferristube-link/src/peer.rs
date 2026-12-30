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

const LONGEST_WAIT: Duration = Duration::from_secs(300);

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
    pub call: Option<AbortHandle>,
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
            call: None,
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

    pub fn on_away(&mut self, status: Status) {
        self.active = None;
        self.status = status;
        self.playback = None;
        self.queue = Arc::default();
    }

    pub fn call_in(&mut self, wait: Duration) {
        self.next_call = Some(Instant::now() + wait);
    }

    // The other device calls as soon as it's back, so this one can slow down a lot.
    pub fn call_later(&mut self) {
        let wait = Duration::from_secs(1 << self.failures.min(9)).min(LONGEST_WAIT);
        self.failures += 1;
        self.call_in(wait.mul_f32(random_range(0.8..1.2)));
    }

    pub fn call_soon(&mut self) {
        self.failures = 0;
        // Both sides notice a lost connection at once and shouldn't both call.
        self.call_in(Duration::from_millis(random_range(50..600)));
    }
}

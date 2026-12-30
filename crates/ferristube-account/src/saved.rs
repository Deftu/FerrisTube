use serde::{Deserialize, Serialize};

use crate::identity::{Identity, ProfileKey};
use crate::profile::GoogleAccount;
use crate::session::{Session, SessionId};

// A session with what is known about who is in it.
#[derive(Clone, Serialize, Deserialize)]
pub struct SavedAccount {
    pub session: Session,
    #[serde(default)]
    chosen: Option<ProfileKey>,
    // What YouTube used while nothing was chosen.
    #[serde(default)]
    default: Option<ProfileKey>,
    #[serde(default)]
    pub google: Vec<GoogleAccount>,
}

// Everything about a saved account except its cookies.
#[derive(Clone)]
pub struct Summary {
    pub session: SessionId,
    pub google: Vec<GoogleAccount>,
    pub active: Option<ProfileKey>,
    pub is_current: bool,
    pub is_ended: bool,
}

impl SavedAccount {
    pub fn new(session: Session) -> Self {
        Self { session, chosen: None, default: None, google: Vec::new() }
    }

    pub fn id(&self) -> SessionId {
        self.session.id
    }

    pub fn identity(&self) -> Identity {
        Identity { session: self.session.id, profile: self.chosen.clone() }
    }

    pub fn summary(&self, current: Option<SessionId>) -> Summary {
        Summary {
            session: self.session.id,
            google: self.google.clone(),
            active: self.active().cloned(),
            is_current: current == Some(self.session.id),
            is_ended: self.session.is_ended(),
        }
    }

    fn active(&self) -> Option<&ProfileKey> {
        self.chosen.as_ref().or(self.default.as_ref())
    }

    // Choosing what is already active changes nothing, so that what was loaded as it stays valid.
    pub fn choose(&mut self, key: ProfileKey) {
        if self.active() != Some(&key) {
            self.chosen = Some(key);
        }
    }

    // `active` is what YouTube was asked as. Returns whether anything is different.
    pub fn describe(&mut self, mut google: Vec<GoogleAccount>, active: ProfileKey) -> bool {
        let known: Vec<_> = self.google.iter().flat_map(|google| &google.profiles).collect();
        for profile in google.iter_mut().flat_map(|google| &mut google.profiles) {
            if let Some(known) = known.iter().find(|known| known.key == profile.key) {
                profile.channel_id = profile.channel_id.take().or_else(|| known.channel_id.clone());
            }
        }
        let default = if self.chosen.is_none() { Some(active) } else { self.default.clone() };
        let is_changed = self.google != google || self.default != default;
        self.google = google;
        self.default = default;
        is_changed
    }

    // Returns whether there were any.
    pub fn forget_google(&mut self, others: &[GoogleAccount]) -> bool {
        let count = self.google.len();
        self.google.retain(|google| !others.iter().any(|other| other.is_same(google)));
        self.google.len() != count
    }
}

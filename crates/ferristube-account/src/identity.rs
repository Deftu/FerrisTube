use serde::{Deserialize, Serialize};

use crate::session::SessionId;

// One session can hold several Google accounts, each with several channels.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProfileKey {
    // The Google account's place in the session.
    pub index: String,
    // None for the Google account's own channel.
    pub page: Option<String>,
}

// Whom a request belongs to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Identity {
    pub session: SessionId,
    // None as long as the person hasn't chosen one: YouTube decides then.
    pub profile: Option<ProfileKey>,
}

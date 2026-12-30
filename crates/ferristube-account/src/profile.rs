use serde::{Deserialize, Serialize};

use crate::identity::ProfileKey;

#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct GoogleAccount {
    pub email: Option<String>,
    pub id: Option<String>,
    pub profiles: Vec<Profile>,
}

// A channel, or a Google account that has none.
#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct Profile {
    pub key: ProfileKey,
    pub name: String,
    pub handle: Option<String>,
    // The number of subscribers, or that there is no channel.
    pub detail: Option<String>,
    pub photo: Option<String>,
    pub channel_id: Option<String>,
}

impl GoogleAccount {
    pub fn is_same(&self, other: &Self) -> bool {
        let is_same_email =
            self.email.as_ref().zip(other.email.as_ref()).is_some_and(|(a, b)| a.eq_ignore_ascii_case(b));
        is_same_email || (self.id.is_some() && self.id == other.id)
    }
}

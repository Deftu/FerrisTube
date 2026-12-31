use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

// What the person has chosen for the extensions they installed, by their ids. Which ones there are is kept with their
// files.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct SavedUserExtensions {
    pub each: BTreeMap<String, Preference>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Preference {
    // Its cards.
    pub is_hidden: bool,
    pub is_folded: bool,
    // Private and unlisted videos too.
    pub hears_private: bool,
}

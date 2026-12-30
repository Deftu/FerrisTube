use std::sync::Arc;

use serde::{Deserialize, Serialize};

use crate::device::clean;

// Twice as long as YouTube allows.
const MAX_LENGTH: usize = 200;

// Like a device's name, it comes from the other side and ends up on the screen.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(from = "String", into = "String")]
pub struct Title(Arc<str>);

impl Title {
    pub fn new(title: &str) -> Self {
        Self(clean(title, MAX_LENGTH).into())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl From<String> for Title {
    fn from(title: String) -> Self {
        Self::new(&title)
    }
}

impl From<Title> for String {
    fn from(title: Title) -> Self {
        title.0.as_ref().to_owned()
    }
}

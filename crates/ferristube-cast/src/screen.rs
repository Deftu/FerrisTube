use std::fmt::{self, Debug, Formatter};

use serde::{Deserialize, Serialize};

const LONGEST: usize = 256;

// Under which YouTube knows the app on one TV. Whoever has it can play videos there, so it's never logged.
#[derive(Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct ScreenId(String);

impl ScreenId {
    pub fn new(id: &str) -> Option<Self> {
        let id = id.trim();
        let is_allowed = |byte: u8| byte.is_ascii_graphic() && byte != b',';
        (!id.is_empty() && id.len() <= LONGEST && id.bytes().all(is_allowed)).then(|| Self(id.to_owned()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl Debug for ScreenId {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        f.write_str("ScreenId")
    }
}

impl TryFrom<String> for ScreenId {
    type Error = &'static str;

    fn try_from(id: String) -> Result<Self, Self::Error> {
        Self::new(&id).ok_or("not the ID of a screen")
    }
}

impl From<ScreenId> for String {
    fn from(id: ScreenId) -> Self {
        id.0
    }
}

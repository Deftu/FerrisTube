use std::fmt::{self, Display, Formatter};
use std::str;

use serde::{Deserialize, Serialize};

const LENGTH: usize = 11;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct VideoId([u8; LENGTH]);

impl VideoId {
    pub fn new(id: &str) -> Option<Self> {
        let id: [u8; LENGTH] = id.as_bytes().try_into().ok()?;
        id.iter().all(|&byte| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_').then_some(Self(id))
    }

    pub fn as_str(&self) -> &str {
        str::from_utf8(&self.0).expect("only ASCII gets in")
    }
}

impl Display for VideoId {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl TryFrom<String> for VideoId {
    type Error = &'static str;

    fn try_from(id: String) -> Result<Self, Self::Error> {
        Self::new(&id).ok_or("not a video ID")
    }
}

impl From<VideoId> for String {
    fn from(id: VideoId) -> Self {
        id.as_str().to_owned()
    }
}

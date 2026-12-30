use serde::{Deserialize, Serialize};

const MAX_LENGTH: usize = 64;

// YouTube's own name of a caption track, like "a.en", or a language, like "pt-BR".
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct CaptionId(String);

impl CaptionId {
    pub fn new(id: &str) -> Option<Self> {
        let is_allowed = |byte: u8| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'-' | b'_');
        (!id.is_empty() && id.len() <= MAX_LENGTH && id.bytes().all(is_allowed)).then(|| Self(id.to_owned()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl TryFrom<String> for CaptionId {
    type Error = &'static str;

    fn try_from(id: String) -> Result<Self, Self::Error> {
        Self::new(&id).ok_or("not a caption track")
    }
}

impl From<CaptionId> for String {
    fn from(id: CaptionId) -> Self {
        id.0
    }
}

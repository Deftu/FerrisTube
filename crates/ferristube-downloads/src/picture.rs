use serde::{Deserialize, Serialize};

const JPEG: &[u8] = &[0xff, 0xd8, 0xff];
const PNG: &[u8] = &[0x89, b'P', b'N', b'G'];

// A small picture that goes with a download, like a chapter's.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Picture {
    pub(crate) address: String,
    // Its name in the download's folder. Nothing until it has loaded.
    #[serde(default)]
    pub(crate) file: Option<String>,
}

impl Picture {
    pub(crate) fn at(address: impl Into<String>) -> Self {
        Self { address: address.into(), file: None }
    }

    // `place` is a file's name without the extension.
    pub(crate) fn is_at(&self, place: &str) -> bool {
        self.file.as_ref().and_then(|file| file.split_once('.')).is_some_and(|(name, _)| name == place)
    }
}

// Nothing if it's no picture that the app can show.
pub fn extension(bytes: &[u8]) -> Option<&'static str> {
    match bytes {
        _ if bytes.starts_with(JPEG) => Some("jpg"),
        _ if bytes.starts_with(PNG) => Some("png"),
        _ if bytes.starts_with(b"RIFF") && bytes.get(8..12) == Some(b"WEBP") => Some("webp"),
        _ => None,
    }
}

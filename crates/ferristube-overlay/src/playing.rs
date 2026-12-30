use bytes::Bytes;
use serde::Serialize;

// What plays, as the page gets it.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Playing {
    pub title: String,
    pub channel: Option<String>,
    // In seconds, at `at`. The page counts on from there by itself.
    pub position: f64,
    // In milliseconds since 1970.
    pub at: i64,
    // In seconds. Nothing for a live stream.
    pub duration: Option<f64>,
    pub speed: f64,
    #[serde(rename = "paused")]
    pub is_paused: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Picture {
    // Tells the page that there is another one.
    pub number: u64,
    kind: &'static str,
    bytes: Bytes,
}

impl Picture {
    const LARGEST: usize = 2 << 20;

    // Nothing if it isn't a picture that every browser shows.
    pub fn new(number: u64, bytes: Vec<u8>) -> Option<Self> {
        let kind = match bytes.as_slice() {
            [0xff, 0xd8, 0xff, ..] => "image/jpeg",
            [0x89, b'P', b'N', b'G', ..] => "image/png",
            [b'R', b'I', b'F', b'F', _, _, _, _, b'W', b'E', b'B', b'P', ..] => "image/webp",
            _ => return None,
        };
        (bytes.len() <= Self::LARGEST).then(|| Self { number, kind, bytes: bytes.into() })
    }

    pub(crate) fn kind(&self) -> &'static str {
        self.kind
    }

    pub(crate) fn bytes(&self) -> Bytes {
        self.bytes.clone()
    }
}

use std::fmt::{Arguments, Debug, Display, Formatter, Result as FmtResult};
use std::str::{FromStr, from_utf8};

use log::Level;
use serde::{Deserialize, Serialize};

use crate::problem::{Problem, ProblemKind};

const LENGTH: usize = 11;

#[derive(Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct VideoId([u8; LENGTH]);

impl VideoId {
    // Other people can get to read the log, so it only names the video for somebody who asks for details.
    pub(crate) fn note(&self, level: Level, what: Arguments<'_>) {
        log::log!(level, "a download: {what}");
        log::debug!("that was {self}");
    }

    pub fn as_str(&self) -> &str {
        from_utf8(&self.0).expect("only ASCII is let in")
    }

    // Windows takes "abc" and "ABC" for the same folder, so the name also says which letters are capital.
    pub(crate) fn folder_name(&self) -> String {
        let capitals = self.0.iter().fold(0_u16, |bits, byte| bits << 1 | u16::from(byte.is_ascii_uppercase()));
        format!("{self}.{capitals:03x}")
    }

    pub(crate) fn from_folder_name(name: &str) -> Option<Self> {
        let id: Self = name.get(..LENGTH)?.parse().ok()?;
        (id.folder_name() == name).then_some(id)
    }
}

impl FromStr for VideoId {
    type Err = Problem;

    fn from_str(id: &str) -> Result<Self, Problem> {
        let bytes = id.as_bytes().try_into().ok();
        bytes
            .filter(|bytes: &[u8; LENGTH]| {
                bytes.iter().all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
            })
            .map(Self)
            .ok_or_else(|| Problem::new(ProblemKind::NotFound, "That isn't a YouTube video."))
    }
}

impl TryFrom<String> for VideoId {
    type Error = Problem;

    fn try_from(id: String) -> Result<Self, Problem> {
        id.parse()
    }
}

impl From<VideoId> for String {
    fn from(id: VideoId) -> Self {
        id.as_str().to_owned()
    }
}

impl Display for VideoId {
    fn fmt(&self, f: &mut Formatter<'_>) -> FmtResult {
        f.write_str(self.as_str())
    }
}

impl Debug for VideoId {
    fn fmt(&self, f: &mut Formatter<'_>) -> FmtResult {
        f.write_str(self.as_str())
    }
}

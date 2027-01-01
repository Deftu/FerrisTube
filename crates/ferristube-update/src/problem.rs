use std::error::Error;
use std::fmt::{Display, Formatter, Result as FmtResult};
use std::io::{Error as IoError, ErrorKind};
use std::time::Duration;

use anyhow::Error as AnyError;
use reqwest::Error as RequestError;

// `kind` decides what the person is told, `detail` is for the log.
#[derive(Debug)]
pub struct Problem {
    pub kind: ProblemKind,
    pub detail: String,
    // How long the server wants to be left alone.
    pub(crate) pause: Option<Duration>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProblemKind {
    // Also when the computer's clock is wrong, as no certificate fits then.
    NoConnection,
    // The server answered, but with an error.
    Refused,
    Unreadable,
    // The signature, the size or the hash is wrong.
    NotGenuine,
    // How many bytes are missing, if that's known.
    NoRoom { missing: Option<u64> },
    Disk,
}

impl Problem {
    pub fn new(kind: ProblemKind, detail: impl Into<String>) -> Self {
        Self { kind, detail: detail.into(), pause: None }
    }

    pub fn disk(error: IoError) -> Self {
        let kind = match error.kind() {
            ErrorKind::StorageFull | ErrorKind::QuotaExceeded => ProblemKind::NoRoom { missing: None },
            _ => ProblemKind::Disk,
        };
        Self::new(kind, error.to_string())
    }

    pub(crate) fn network(error: RequestError) -> Self {
        Self::new(ProblemKind::NoConnection, format!("{:#}", AnyError::from(error.without_url())))
    }

    pub(crate) fn unreadable(detail: impl Into<String>) -> Self {
        Self::new(ProblemKind::Unreadable, detail)
    }

    pub(crate) fn not_genuine(detail: impl Into<String>) -> Self {
        Self::new(ProblemKind::NotGenuine, detail)
    }
}

impl Display for Problem {
    fn fmt(&self, f: &mut Formatter<'_>) -> FmtResult {
        write!(f, "{:?}: {}", self.kind, self.detail)
    }
}

impl Error for Problem {}

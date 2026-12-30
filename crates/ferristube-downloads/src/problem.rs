use std::error::Error;
use std::fmt::{Display, Formatter, Result as FmtResult};
use std::io::{Error as IoError, ErrorKind};

use anyhow::Error as AnyError;
use ferristube_innertube::Refused;
use reqwest::{Error as RequestError, StatusCode};
use serde::{Deserialize, Serialize};

// `message` is for the person, `kind` for choosing what to offer them.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Problem {
    pub kind: ProblemKind,
    pub message: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProblemKind {
    BotCheck,
    NeedsSignIn,
    // The video is there once the person agrees to see it.
    Warning,
    Live,
    // Protected, or in a form that can't be saved.
    NoStreams,
    // What else YouTube says no to: private, removed, not in this country.
    Unavailable,
    ChoiceUnavailable,
    StreamRefused,
    TooManyRequests,
    KeepsChanging,
    Network,
    DiskFull,
    Disk,
    InUse,
    FilesMissing,
    Damaged,
    NewerVersion,
    AlreadyDownloaded,
    NotFinished,
    NotFound,
    FileExists,
    Export,
    Cancelled,
    Closed,
    #[serde(other)]
    Other,
}

impl Problem {
    pub(crate) fn new(kind: ProblemKind, message: impl Into<String>) -> Self {
        Self { kind, message: message.into() }
    }

    pub(crate) fn from_site(error: &AnyError) -> Self {
        let Some(refused) = error.downcast_ref::<Refused>() else {
            log::warn!("asking YouTube for a video to download: {error:#}");
            let request = error.chain().find_map(|cause| cause.downcast_ref::<RequestError>());
            return match request.map(RequestError::status) {
                Some(Some(StatusCode::TOO_MANY_REQUESTS)) => Self::too_many_requests(),
                Some(_) => Self::network(),
                None => Self::new(ProblemKind::Other, "FerrisTube can't read YouTube's answer. Try again later."),
            };
        };
        let kind = match &*refused.status {
            _ if refused.is_bot_check() => ProblemKind::BotCheck,
            _ if refused.needs_sign_in() => ProblemKind::NeedsSignIn,
            _ if refused.warning.is_some() => ProblemKind::Warning,
            "LIVE" => return Self::new(ProblemKind::Live, "This is live now. You can download it when it's over."),
            "NO_STREAMS" => {
                return Self::new(
                    ProblemKind::NoStreams,
                    "This video can't be downloaded. It may be protected, like films on YouTube are.",
                );
            }
            _ => ProblemKind::Unavailable,
        };
        match refused.warning.as_ref().and_then(|warning| warning.detail.as_ref()) {
            Some(detail) => Self::new(kind, format!("{} {detail}", refused.reason)),
            None => Self::new(kind, refused.reason.clone()),
        }
    }

    pub(crate) fn network() -> Self {
        Self::new(ProblemKind::Network, "Can't reach YouTube. Check your connection and try again.")
    }

    pub(crate) fn too_many_requests() -> Self {
        let message = "YouTube is getting too many requests from you. Try again later.";
        Self::new(ProblemKind::TooManyRequests, message)
    }

    pub(crate) fn from_io(error: &IoError) -> Self {
        match error.kind() {
            ErrorKind::StorageFull | ErrorKind::QuotaExceeded => {
                Self::new(ProblemKind::DiskFull, "The drive is full. Free up some space, then resume.")
            }
            ErrorKind::FileTooLarge => Self::new(ProblemKind::Disk, "This drive can't store files this large."),
            _ if is_in_use(error) => {
                Self::new(ProblemKind::InUse, "Another program is using these files. Close it and try again.")
            }
            _ => Self::new(ProblemKind::Disk, format!("Can't use the downloads folder: {error}")),
        }
    }

    pub(crate) fn disk_full(needed: u64, free: u64) -> Self {
        let message = format!(
            "Not enough space: this needs {}, and only {} is free. Free up some space, then resume.",
            megabytes(needed),
            megabytes(free)
        );
        Self::new(ProblemKind::DiskFull, message)
    }

    pub(crate) fn not_found() -> Self {
        Self::new(ProblemKind::NotFound, "This video isn't in your downloads.")
    }

    pub(crate) fn closed() -> Self {
        Self::new(ProblemKind::Closed, "Downloads are closed.")
    }
}

// Windows' own number for a file that another program holds. Rust has no name for it.
const SHARING_VIOLATION: i32 = 32;

fn is_in_use(error: &IoError) -> bool {
    matches!(error.kind(), ErrorKind::ResourceBusy | ErrorKind::ExecutableFileBusy)
        || error.raw_os_error() == Some(SHARING_VIOLATION)
}

fn megabytes(bytes: u64) -> String {
    const GIGABYTE: u64 = 1 << 30;
    if bytes >= GIGABYTE {
        format!("{:.1} GB", bytes as f64 / GIGABYTE as f64)
    } else {
        format!("{} MB", bytes.div_ceil(1 << 20))
    }
}

impl Display for Problem {
    fn fmt(&self, f: &mut Formatter<'_>) -> FmtResult {
        f.write_str(&self.message)
    }
}

impl Error for Problem {}

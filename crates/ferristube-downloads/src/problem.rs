use std::error::Error;
use std::fmt::{Display, Formatter, Result as FmtResult};
use std::io::{Error as IoError, ErrorKind};

use anyhow::Error as AnyError;
use ferristube_innertube::Refused;
use reqwest::{Error as RequestError, StatusCode};
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::{Value, from_value};

use crate::why::Why;

// `kind` is for choosing what to offer the person.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Problem {
    pub kind: ProblemKind,
    // In YouTube's words. With a reason of ours, it's only there for versions that don't know `why`.
    message: String,
    #[serde(default, skip_serializing_if = "Option::is_none", deserialize_with = "known")]
    why: Option<Why>,
}

// A newer version may have saved a reason that this one doesn't know. The sentence is still there then.
fn known<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Option<Why>, D::Error> {
    Ok(from_value(Value::deserialize(deserializer)?).ok())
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
        Self { kind, message: message.into(), why: None }
    }

    pub(crate) fn because(kind: ProblemKind, why: Why) -> Self {
        Self { kind, message: why.text().into_owned(), why: Some(why) }
    }

    // For the person, in the language that is chosen now.
    pub fn text(&self) -> String {
        self.why.as_ref().map_or_else(|| self.message.clone(), |why| why.text().into_owned())
    }

    pub(crate) fn from_site(error: &AnyError) -> Self {
        let Some(refused) = error.downcast_ref::<Refused>() else {
            log::warn!("asking YouTube for a video to download: {error:#}");
            let request = error.chain().find_map(|cause| cause.downcast_ref::<RequestError>());
            return match request.map(RequestError::status) {
                Some(Some(StatusCode::TOO_MANY_REQUESTS)) => Self::too_many_requests(),
                Some(_) => Self::network(),
                None => Self::because(ProblemKind::Other, Why::Unreadable),
            };
        };
        let kind = match &*refused.status {
            _ if refused.is_bot_check() => ProblemKind::BotCheck,
            _ if refused.needs_sign_in() => ProblemKind::NeedsSignIn,
            _ if refused.warning.is_some() => ProblemKind::Warning,
            "LIVE" => return Self::because(ProblemKind::Live, Why::Live),
            "NO_STREAMS" => {
                return Self::because(ProblemKind::NoStreams, Why::NoStreams);
            }
            _ => ProblemKind::Unavailable,
        };
        match refused.warning.as_ref().and_then(|warning| warning.detail.as_ref()) {
            Some(detail) => Self::new(kind, format!("{} {detail}", refused.reason)),
            None => Self::new(kind, refused.reason.clone()),
        }
    }

    pub(crate) fn network() -> Self {
        Self::because(ProblemKind::Network, Why::NoConnection)
    }

    pub(crate) fn too_many_requests() -> Self {
        Self::because(ProblemKind::TooManyRequests, Why::TooManyRequests)
    }

    pub(crate) fn from_io(error: &IoError) -> Self {
        match error.kind() {
            ErrorKind::StorageFull | ErrorKind::QuotaExceeded => Self::because(ProblemKind::DiskFull, Why::NoSpace),
            ErrorKind::FileTooLarge => Self::because(ProblemKind::Disk, Why::FileTooLarge),
            _ if is_in_use(error) => Self::because(ProblemKind::InUse, Why::InUse),
            _ => Self::because(ProblemKind::Disk, Why::FolderUnusable(error.to_string())),
        }
    }

    pub(crate) fn disk_full(needed: u64, free: u64) -> Self {
        Self::because(ProblemKind::DiskFull, Why::NeedsSpace { needed, free })
    }

    pub(crate) fn not_found() -> Self {
        Self::because(ProblemKind::NotFound, Why::NotFound)
    }

    pub(crate) fn closed() -> Self {
        Self::because(ProblemKind::Closed, Why::Closed)
    }
}

// Windows' own number for a file that another program holds. Rust has no name for it.
const SHARING_VIOLATION: i32 = 32;

fn is_in_use(error: &IoError) -> bool {
    matches!(error.kind(), ErrorKind::ResourceBusy | ErrorKind::ExecutableFileBusy)
        || error.raw_os_error() == Some(SHARING_VIOLATION)
}

impl Display for Problem {
    fn fmt(&self, f: &mut Formatter<'_>) -> FmtResult {
        match &self.why {
            // Somebody's folders and the titles of videos stay out of the log.
            Some(Why::DamagedFolder(_)) => f.write_str("DamagedFolder"),
            Some(Why::DetailsExist(_)) => f.write_str("DetailsExist"),
            Some(why) => write!(f, "{why:?}"),
            None => f.write_str(&self.message),
        }
    }
}

impl Error for Problem {}

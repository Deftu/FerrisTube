use std::borrow::Cow;

use ferristube_text::{Text, download_errors as texts};
use serde::{Deserialize, Serialize};

// What the person is told about a problem. It's saved with a download instead of the sentence, as the language can be
// another one by the time that somebody reads it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Why {
    AlreadyDownloaded,
    BrokenVideo,
    Cancelled,
    CannotSaveThere,
    Closed,
    Damaged,
    DamagedFolder(String),
    // With the name of the file that is in the way.
    DetailsExist(String),
    DetailsNotSaved,
    FileExists,
    FileTooLarge,
    FilesMissing,
    FolderElsewhere,
    FolderInUse,
    // What the system says.
    FolderUnusable(String),
    InUse,
    KeepsChanging,
    Live,
    NeedsSpace { needed: u64, free: u64 },
    NewerVersion,
    NoAudioTrack,
    NoCaptions,
    NoConnection,
    NoQuality,
    NoSpace,
    NoSpaceToExport,
    NoStreams,
    NotAVideo,
    NotFinished,
    NotFound,
    OwnFolder,
    // With the code of YouTube's answer.
    Refused(u16),
    SomethingWrong,
    TooManyRequests,
    Unreadable,
}

impl Why {
    pub fn text(&self) -> Cow<'static, str> {
        let text: Text = match self {
            Self::DamagedFolder(folder) => return texts::damaged_folder(folder).into(),
            Self::DetailsExist(name) => return texts::details_exist(name).into(),
            Self::FolderUnusable(reason) => return texts::folder_unusable(reason).into(),
            Self::NeedsSpace { needed, free } => {
                let (needed, free) = (megabytes(*needed), megabytes(*free));
                return texts::needs_space(texts::NeedsSpaceValues { needed: &needed, free: &free }).into();
            }
            Self::Refused(status) => return texts::refused(&status.to_string()).into(),
            Self::AlreadyDownloaded => texts::ALREADY_DOWNLOADED,
            Self::BrokenVideo => texts::BROKEN_VIDEO,
            Self::Cancelled => texts::CANCELLED,
            Self::CannotSaveThere => texts::CANNOT_SAVE_THERE,
            Self::Closed => texts::CLOSED,
            Self::Damaged => texts::DAMAGED,
            Self::DetailsNotSaved => texts::DETAILS_NOT_SAVED,
            Self::FileExists => texts::FILE_EXISTS,
            Self::FileTooLarge => texts::FILE_TOO_LARGE,
            Self::FilesMissing => texts::FILES_MISSING,
            Self::FolderElsewhere => texts::FOLDER_ELSEWHERE,
            Self::FolderInUse => texts::FOLDER_IN_USE,
            Self::InUse => texts::IN_USE,
            Self::KeepsChanging => texts::KEEPS_CHANGING,
            Self::Live => texts::LIVE,
            Self::NewerVersion => texts::NEWER_VERSION,
            Self::NoAudioTrack => texts::NO_AUDIO_TRACK,
            Self::NoCaptions => texts::NO_CAPTIONS,
            Self::NoConnection => texts::NO_CONNECTION,
            Self::NoQuality => texts::NO_QUALITY,
            Self::NoSpace => texts::NO_SPACE,
            Self::NoSpaceToExport => texts::NO_SPACE_TO_EXPORT,
            Self::NoStreams => texts::NO_STREAMS,
            Self::NotAVideo => texts::NOT_A_VIDEO,
            Self::NotFinished => texts::NOT_FINISHED,
            Self::NotFound => texts::NOT_FOUND,
            Self::OwnFolder => texts::OWN_FOLDER,
            Self::SomethingWrong => texts::SOMETHING_WRONG,
            Self::TooManyRequests => texts::TOO_MANY_REQUESTS,
            Self::Unreadable => texts::UNREADABLE,
        };
        text.get().into()
    }
}

fn megabytes(bytes: u64) -> String {
    const GIGABYTE: u64 = 1 << 30;
    if bytes >= GIGABYTE {
        format!("{:.1} GB", bytes as f64 / GIGABYTE as f64)
    } else {
        format!("{} MB", bytes.div_ceil(1 << 20))
    }
}

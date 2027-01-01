use ferristube_backend::{Word, word};
use ferristube_downloads::VideoId;
use ferristube_ui::downloads::Kind;
use gpui::{App, SharedString};

use crate::icons::Icon;
use crate::player::AGREE;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Deed {
    Play,
    Pause,
    Resume,
    TryAgain,
    Agree,
    Cancel,
    StopSaving,
    More,
}

// Where the keys can be.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stop {
    // The button that pauses or resumes all of them.
    All,
    Row(VideoId, Deed),
    ShowAll,
}

impl Deed {
    // The main one first. A click on the row itself plays it.
    pub fn of(kind: Kind, is_exported: bool) -> &'static [Self] {
        match kind {
            Kind::Running | Kind::Waiting => &[Self::Pause, Self::Cancel],
            Kind::Paused => &[Self::Resume, Self::Cancel],
            Kind::Failed => &[Self::TryAgain, Self::Cancel],
            Kind::Warned => &[Self::Agree, Self::Cancel],
            Kind::Finished if is_exported => &[Self::Play, Self::StopSaving, Self::More],
            Kind::Finished => &[Self::Play, Self::More],
        }
    }

    pub fn icon(self) -> Icon {
        match self {
            Self::Play | Self::Resume => Icon::Play,
            Self::Pause => Icon::Pause,
            Self::TryAgain => Icon::Replay,
            Self::Agree => Icon::Check,
            Self::Cancel | Self::StopSaving => Icon::Close,
            Self::More => Icon::More,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Play => "Play",
            Self::Pause => "Pause",
            Self::Resume => "Resume",
            Self::TryAgain => "Try again",
            Self::Agree => AGREE,
            Self::Cancel => "Cancel download",
            Self::StopSaving => "Cancel",
            Self::More => "More actions",
        }
    }

    pub fn label(self, cx: &App) -> SharedString {
        match self {
            Self::StopSaving => word(Word::Cancel, cx),
            Self::More => word(Word::MoreActions, cx),
            _ => self.name().into(),
        }
    }
}

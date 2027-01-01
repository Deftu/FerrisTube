use ferristube_ui::downloads::megabytes;
use ferristube_update::{Offer, Package, ProblemKind, Stage, Way};
use gpui::SharedString;
use jiff::tz::TimeZone;
use jiff::{Timestamp, ZonedDateTime};

use super::{Face, Step, Updates};

// What a button does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Deed {
    Check,
    Update,
    TryAgain,
    Stop,
    ShowNews,
    OpenDownloadPage,
    Later,
    Restart,
    NextStart,
    CancelRestart,
}

impl Deed {
    fn label(self) -> &'static str {
        match self {
            Self::Check => "Check now",
            Self::Update => "Update",
            Self::TryAgain => "Try again",
            Self::Stop => "Stop",
            Self::ShowNews => "What's new",
            Self::OpenDownloadPage => "Open the download page",
            Self::Later => "Later",
            Self::Restart => "Restart now",
            Self::NextStart => "At the next start",
            Self::CancelRestart => "Cancel",
        }
    }
}

pub(super) struct CardWords {
    pub title: SharedString,
    pub line: Option<SharedString>,
    pub percent: Option<u8>,
    pub buttons: Vec<(Deed, SharedString)>,
    pub can_close: bool,
}

// What "Version" says in the settings.
pub struct RowWords {
    pub text: SharedString,
    pub button: Option<(Deed, SharedString)>,
    // The button waits for an answer.
    pub is_checking: bool,
}

pub(super) fn card_words(face: Face, updates: &Updates) -> CardWords {
    let version = updates.offer().map(|offer| offer.version.to_string()).unwrap_or_default();
    let (title, line, deeds): (SharedString, Option<SharedString>, &[Deed]) = match face {
        Face::News => {
            let deeds: &[Deed] = match updates.offer().map(|offer| &offer.way) {
                Some(Way::Install(_)) => &[Deed::Update, Deed::ShowNews, Deed::Later],
                _ => &[Deed::ShowNews, Deed::Later],
            };
            (format!("FerrisTube {version} is out").into(), None, deeds)
        }
        Face::Loading => {
            (format!("Downloading FerrisTube {version}").into(), progress(&updates.state.stage), &[Deed::Stop])
        }
        Face::LoadFailed(problem) => {
            let (title, line) = load_problem(problem);
            (title.into(), Some(line), &[Deed::TryAgain])
        }
        Face::Ready => (
            "Ready to install".into(),
            Some("FerrisTube has to restart for it.".into()),
            &[Deed::Restart, Deed::NextStart],
        ),
        Face::Waiting => {
            let line = "FerrisTube restarts after that.";
            ("Your downloads finish first".into(), Some(line.into()), &[Deed::CancelRestart])
        }
        Face::Restarting => ("FerrisTube is about to restart".into(), None, &[]),
        Face::Failed => {
            let line = format!("You still have {}.", updates.running);
            ("The update couldn't be installed".into(), Some(line.into()), &[Deed::OpenDownloadPage])
        }
    };
    let package = package(updates.offer().map(AsRef::as_ref));
    let label = |deed: Deed| match (deed, package) {
        (Deed::Update, Some(package)) => format!("Update, {}", megabytes(package.size)).into(),
        _ => deed.label().into(),
    };
    CardWords {
        title,
        line,
        percent: updates.percent(),
        buttons: deeds.iter().map(|&deed| (deed, label(deed))).collect(),
        can_close: !matches!(face, Face::News | Face::Restarting),
    }
}

pub fn row_words(updates: &Updates) -> RowWords {
    let state = &updates.state;
    let (text, deed) = match &state.stage {
        _ if updates.step == Step::Failed => {
            let text = format!("The update couldn't be installed. You still have {}.", updates.running);
            (text.into(), Some(Deed::OpenDownloadPage))
        }
        Stage::Loading { offer, .. } => {
            let text = match progress(&state.stage) {
                Some(progress) => format!("Downloading {}: {progress}", offer.version),
                None => format!("Downloading {}", offer.version),
            };
            (text.into(), Some(Deed::Stop))
        }
        Stage::Ready { offer, .. } => match updates.step {
            Step::Keeping | Step::Kept => {
                (format!("{} goes in the next time you start FerrisTube", offer.version).into(), Some(Deed::Restart))
            }
            Step::Waiting => {
                ("Your downloads finish first. FerrisTube restarts after that.".into(), Some(Deed::CancelRestart))
            }
            Step::Idle => (format!("{} is ready to install", offer.version).into(), Some(Deed::Restart)),
            _ => ("FerrisTube is about to restart".into(), None),
        },
        Stage::Available(offer) => match (&offer.way, state.load_problem) {
            (Way::Install(_), Some(problem)) => {
                let (title, line) = load_problem(problem);
                (format!("{title}. {line}").into(), Some(Deed::TryAgain))
            }
            (Way::Install(_), None) => (available(offer), Some(Deed::Update)),
            (Way::Page, _) => (available(offer), Some(Deed::ShowNews)),
            (Way::SystemTooOld { .. }, _) => {
                let text = format!("{} is out, but it needs a newer version of your system", offer.version);
                (text.into(), Some(Deed::Check))
            }
        },
        Stage::Nothing if state.is_checking => ("Checking...".into(), Some(Deed::Check)),
        Stage::Nothing => {
            let text = match (state.check_problem, state.checked) {
                (Some(problem), _) => check_problem(problem).into(),
                (None, Some(checked)) => up_to_date(checked),
                (None, None) => "Not checked yet".into(),
            };
            (text, Some(Deed::Check))
        }
    };
    RowWords { text, button: deed.map(|deed| (deed, deed.label().into())), is_checking: state.is_checking }
}

fn available(offer: &Offer) -> SharedString {
    format!("{} is available", offer.version).into()
}

fn package(offer: Option<&Offer>) -> Option<&Package> {
    match &offer?.way {
        Way::Install(package) => Some(package),
        _ => None,
    }
}

fn progress(stage: &Stage) -> Option<SharedString> {
    let Stage::Loading { offer, loaded } = stage else { return None };
    let size = package(Some(offer))?.size;
    Some(format!("{} of {}", megabytes(*loaded), megabytes(size)).into())
}

fn up_to_date(checked: Timestamp) -> SharedString {
    let day = checked.to_zoned_datetime(TimeZone::system()).date();
    let today = ZonedDateTime::now().date();
    if day == today {
        "Up to date, checked today".into()
    } else if today.yesterday().is_ok_and(|yesterday| day == yesterday) {
        "Up to date, checked yesterday".into()
    } else {
        format!("Up to date, checked on {}", day.strftime("%b %-d, %Y")).into()
    }
}

fn check_problem(problem: ProblemKind) -> &'static str {
    match problem {
        ProblemKind::NoConnection => "GitHub didn't answer. Check your connection and your computer's clock.",
        ProblemKind::NotGenuine => "The new version isn't signed by us, so FerrisTube ignores it.",
        _ => "GitHub has a problem right now. Try again later.",
    }
}

fn load_problem(problem: ProblemKind) -> (&'static str, SharedString) {
    let missed = "The update didn't download";
    match problem {
        ProblemKind::NoConnection => (missed, "Check your connection and your computer's clock.".into()),
        ProblemKind::Refused | ProblemKind::Unreadable => {
            (missed, "GitHub has a problem right now. Try again later.".into())
        }
        ProblemKind::NotGenuine => (missed, "The file was damaged, so FerrisTube deleted it.".into()),
        ProblemKind::NoRoom { missing: Some(missing) } => {
            ("There isn't enough room", format!("Free up {} and try again.", megabytes(missing)).into())
        }
        ProblemKind::NoRoom { missing: None } => {
            ("There isn't enough room", "Free up some space and try again.".into())
        }
        ProblemKind::Disk => ("The update couldn't be saved", "FerrisTube can't write to your drive.".into()),
    }
}

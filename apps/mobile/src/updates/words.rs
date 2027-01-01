use ferristube_backend::{Word, word};
use ferristube_log::{has_details, last_crash};
use ferristube_phone_sys::Refusal;
use ferristube_ui::downloads::megabytes;
use ferristube_update::{ProblemKind, Stage, Way};
use gpui::{App, SharedString};
use jiff::tz::TimeZone;
use jiff::{Timestamp, ZonedDateTime};

use super::{Face, Step, Updates};

// The questions before a download, each with what the answer is called.
pub(super) const COST: (&str, &str) = ("You're on mobile data", "Download anyway");
pub(super) const PERMISSION: (&str, &str) = ("Android needs your permission", "Open Android's settings");

// What a button does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Deed {
    Check,
    Update,
    TryAgain,
    Stop,
    ShowNews,
    OpenDownloadPage,
    ShowHow,
    Later,
    Install,
    CancelInstall,
    SaveReport,
    // For a log that "Detailed logging" has written into.
    SaveWithoutIds,
    // On GitHub.
    ReportFault,
    NoReport,
}

const WITH_IDS: &str = "A report can help us fix it. \"Detailed logging\" was on, so it also has the IDs of videos and \
                        channels you opened. FerrisTube never sends it by itself.";

impl Deed {
    fn label(self, cx: &App) -> SharedString {
        let ours = match self {
            Self::Check => "Check now",
            Self::Update => "Update",
            Self::TryAgain => "Try again",
            Self::Stop => "Stop",
            Self::ShowNews => "What's new",
            Self::OpenDownloadPage => "Open the download page",
            Self::ShowHow => "Show me how",
            Self::Later => "Later",
            Self::Install => "Install now",
            Self::CancelInstall => return word(Word::Cancel, cx),
            Self::SaveReport => "Save a report",
            Self::SaveWithoutIds => "Save without IDs",
            Self::ReportFault => "Open GitHub",
            Self::NoReport => "No thanks",
        };
        ours.into()
    }
}

pub(super) struct CardWords {
    pub title: SharedString,
    pub line: Option<SharedString>,
    pub percent: Option<u8>,
    pub buttons: Vec<(Deed, SharedString)>,
    pub can_close: bool,
}

// What is below "Version" in the settings.
pub struct RowWords {
    pub text: SharedString,
    pub button: Option<(Deed, SharedString)>,
    // The button waits for an answer.
    pub is_checking: bool,
}

pub(super) fn cost(size: u64) -> SharedString {
    format!("The update is {}.", megabytes(size)).into()
}

pub(super) fn permission() -> SharedString {
    "Turn on \"Allow from this source\" on the next page and come back, so that FerrisTube can install its updates."
        .into()
}

pub(super) fn card_words(face: Face, updates: &Updates, cx: &App) -> CardWords {
    let version = updates.offer().map(|offer| offer.version.to_string()).unwrap_or_default();
    let (title, line, deeds): (SharedString, Option<SharedString>, &[Deed]) = match face {
        Face::Crashed => (
            last_end().into(),
            Some(
                if has_details() {
                    WITH_IDS
                } else {
                    "A report can help us fix it. FerrisTube never sends one by itself."
                }
                .into(),
            ),
            reports(),
        ),
        Face::Reported => (
            "Report saved".into(),
            Some(
                "Read through it first. If you're fine with what's in it, attach it to a bug report on GitHub.".into(),
            ),
            &[Deed::ReportFault],
        ),
        Face::NotReported => ("The report wasn't saved".into(), Some("Try another folder.".into()), reports()),
        Face::News => {
            let is_ours = updates.package().is_some();
            let deeds: &[Deed] =
                if is_ours { &[Deed::Update, Deed::ShowNews, Deed::Later] } else { &[Deed::ShowNews, Deed::Later] };
            let line = (!is_ours && updates.has_stores).then(|| STORES.into());
            (format!("FerrisTube {version} is out").into(), line, deeds)
        }
        Face::Loading => (format!("Downloading FerrisTube {version}").into(), progress(updates), &[Deed::Stop]),
        Face::LoadFailed(problem) => {
            let (title, line) = load_problem(problem);
            (title.into(), Some(line), &[Deed::TryAgain])
        }
        Face::Ready => {
            let line = "FerrisTube closes for it. Open it again afterwards.";
            ("Ready to install".into(), Some(line.into()), &[Deed::Install, Deed::Later])
        }
        Face::Waiting => {
            let line = "FerrisTube closes and installs the update after that.";
            ("Your downloads finish first".into(), Some(line.into()), &[Deed::CancelInstall])
        }
        Face::Installing => {
            (format!("Installing FerrisTube {version}").into(), Some("FerrisTube closes in a moment.".into()), &[])
        }
        Face::Refused(refusal) => {
            let (title, line, deeds) = refusal_words(refusal, updates);
            (title.into(), Some(line), deeds)
        }
    };
    let label = |deed: Deed| match (deed, updates.package()) {
        (Deed::Update, Some(package)) => format!("Update, {}", megabytes(package.size)).into(),
        _ => deed.label(cx),
    };
    CardWords {
        title,
        line,
        percent: updates.percent(),
        buttons: deeds.iter().map(|&deed| (deed, label(deed))).collect(),
        can_close: !deeds.contains(&Deed::Later) && !deeds.contains(&Deed::NoReport) && face != Face::Installing,
    }
}

const STORES: &str = "AltStore and SideStore can install it for you. You can also get it from the release page.";

// `is_watching` is whether a video ends with the app.
pub fn row_words(updates: &Updates, is_watching: bool, cx: &App) -> RowWords {
    let state = &updates.state;
    let version = updates.offer().map(|offer| offer.version.to_string()).unwrap_or_default();
    let (text, deed): (SharedString, Option<Deed>) = match &state.stage {
        Stage::Loading { .. } => {
            let text = match progress(updates) {
                Some(progress) => format!("Downloading {version}: {progress}"),
                None => format!("Downloading {version}"),
            };
            (text.into(), Some(Deed::Stop))
        }
        Stage::Ready { .. } => match updates.step {
            Step::Idle => {
                let end = if is_watching { ", and your video stops" } else { "" };
                let text = format!("{version} is ready to install. FerrisTube closes for it{end}.");
                (text.into(), Some(Deed::Install))
            }
            Step::Waiting | Step::Due => {
                let text = "Your downloads finish first. FerrisTube closes and installs the update after that.";
                (text.into(), Some(Deed::CancelInstall))
            }
            Step::Installing => ("FerrisTube closes in a moment".into(), None),
            Step::Refused(refusal) => {
                let (title, line, deeds) = refusal_words(refusal, updates);
                (format!("{title}. {line}").into(), deeds.first().copied().or(Some(Deed::Check)))
            }
            Step::Lost => (available(&version), Some(Deed::Update)),
            Step::Again => (available(&version), None),
        },
        Stage::Available(offer) => match (&offer.way, state.load_problem) {
            (Way::Install(_), Some(problem)) => {
                let (title, line) = load_problem(problem);
                (format!("{title}. {line}").into(), Some(Deed::TryAgain))
            }
            (Way::Install(_), None) => (available(&version), Some(Deed::Update)),
            (Way::Page, _) => (available(&version), Some(Deed::ShowNews)),
            (Way::SystemTooOld { .. }, _) => {
                (format!("{version} is out, but it needs a newer version of Android").into(), Some(Deed::Check))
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
    let is_checking = state.is_checking && deed == Some(Deed::Check);
    RowWords { text, button: deed.map(|deed| (deed, deed.label(cx))), is_checking }
}

fn available(version: &str) -> SharedString {
    format!("{version} is available").into()
}

fn progress(updates: &Updates) -> Option<SharedString> {
    let Stage::Loading { loaded, .. } = &updates.state.stage else { return None };
    Some(format!("{} of {}", megabytes(*loaded), megabytes(updates.package()?.size)).into())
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
        ProblemKind::NoConnection => "GitHub didn't answer. Check your connection and your phone's clock.",
        ProblemKind::NotGenuine => "The new version isn't signed by us, so FerrisTube ignores it.",
        _ => "GitHub has a problem right now. Try again later.",
    }
}

fn load_problem(problem: ProblemKind) -> (&'static str, SharedString) {
    let missed = "The update didn't download";
    match problem {
        ProblemKind::NoConnection => (missed, "Check your connection and your phone's clock.".into()),
        ProblemKind::Refused | ProblemKind::Unreadable => {
            (missed, "The server has a problem right now. Try again later.".into())
        }
        ProblemKind::NotGenuine => (missed, "The file was damaged, so FerrisTube deleted it.".into()),
        ProblemKind::NoRoom { missing: Some(missing) } => {
            (NO_ROOM, format!("Free up {} and try again.", megabytes(missing)).into())
        }
        ProblemKind::NoRoom { missing: None } => (NO_ROOM, "Free up some space and try again.".into()),
        ProblemKind::Disk => ("The update couldn't be saved", "FerrisTube can't write to your phone's storage.".into()),
    }
}

const NO_ROOM: &str = "There isn't enough room";

// A title, what to say below it, and what can be done.
fn refusal_words(refusal: Refusal, updates: &Updates) -> (&'static str, SharedString, &'static [Deed]) {
    let failed = "The update couldn't be installed";
    match refusal {
        Refusal::NotAllowed => {
            (failed, "Your phone doesn't let FerrisTube install updates.".into(), &[Deed::OpenDownloadPage])
        }
        Refusal::Unverified => {
            (failed, "Android only allows this after a setup that takes 24 hours.".into(), &[Deed::ShowHow])
        }
        Refusal::OtherKey => {
            let line = "This copy came from somewhere else. Remove it and install FerrisTube from the download page. \
                        That deletes your settings and downloads.";
            (failed, line.into(), &[Deed::OpenDownloadPage])
        }
        Refusal::Older => (failed, "You already have a newer version.".into(), &[]),
        Refusal::NoRoom => (NO_ROOM, "Free up some space and try again.".into(), &[Deed::TryAgain]),
        Refusal::Unfit => (failed, "This version doesn't run on your phone.".into(), &[]),
        refusal => {
            let why = match refusal {
                Refusal::Damaged => "The file was damaged. ",
                Refusal::Gone => "The download is gone. ",
                _ => "",
            };
            let line = format!("{why}You still have {}.", updates.running);
            (failed, line.into(), &[Deed::TryAgain, Deed::OpenDownloadPage])
        }
    }
}

fn reports() -> &'static [Deed] {
    if has_details() {
        &[Deed::SaveReport, Deed::SaveWithoutIds, Deed::NoReport]
    } else {
        &[Deed::SaveReport, Deed::NoReport]
    }
}

fn last_end() -> &'static str {
    if last_crash().is_some_and(|crash| crash.is_freeze) {
        "FerrisTube stopped responding"
    } else {
        "FerrisTube closed unexpectedly"
    }
}

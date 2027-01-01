use ferristube_data_sys::{Left, Thing, Why};
use ferristube_ui::downloads::megabytes;
use gpui::SharedString;

pub const TITLE: &str = "Delete all my data?";
pub const LEAD: &str =
    "This deletes everything FerrisTube has saved on this computer, and then closes it. You can't undo this.";
pub const SETTINGS: &str = "Settings, history, sign-ins and extensions";
pub const REST: &str = "Cache and voice search";
pub const VIDEOS: &str = "Also delete my downloaded videos";
pub const LOOKING: &str = "Adding up the sizes...";
pub const OWN: &str = "Screenshots, backups and videos you saved as files are yours and stay.";
pub const SESSION: &str =
    "Google keeps your session open. You can end it in the list of devices in your Google account.";
pub const PORTABLE: &str = "If FerrisTube is also installed on this PC, you'll be signed out there too.";
pub const OTHERS: &str = "Another copy of FerrisTube is open. Close it first.";
pub const NOT_STARTED: &str = "That didn't work, and nothing was deleted. Restart FerrisTube and try again.";
pub const DELETE: &str = "Delete and close";

pub const DELETING: &str = "Deleting your data";
pub const ALL_GONE: &str = "Your data is deleted";
pub const SOME_LEFT: &str = "Some of it is still here";
pub const NOTHING_DONE: &str = "Nothing was deleted";
pub const CLOSE: &str = "Close";

pub fn size(bytes: u64) -> String {
    const SMALLEST: u64 = 100 << 10;
    if bytes < SMALLEST { "less than 0.1 MB".into() } else { megabytes(bytes) }
}

pub fn videos(count: u32, bytes: u64) -> String {
    match count {
        1 => format!("1 video, {}", size(bytes)),
        _ => format!("{count} videos, {}", size(bytes)),
    }
}

// Before anything is deleted. `folder` is as others may see it.
pub fn stays(folder: &str, why: &Why) -> SharedString {
    match why {
        Why::DriveMissing => format!("Videos in {folder} stay, because that drive isn't connected.").into(),
        _ => format!("Videos in {folder} stay, because it leads to another folder.").into(),
    }
}

pub fn left(left: &Left) -> SharedString {
    let Thing::Path(place) = &left.what else {
        return "Your saved sign-ins. The system didn't allow deleting them.".into();
    };
    let place = match left.bytes {
        0 => place.display().to_string(),
        bytes => format!("{} ({})", place.display(), size(bytes)),
    };
    match &left.why {
        Why::Open => format!("{place}. Another program has it open."),
        Why::DriveMissing => format!("{place}. This drive isn't connected."),
        Why::Refused => format!("{place}. The system didn't allow deleting it."),
        Why::LeadsElsewhere(to) => format!("{place}. It leads to {}, which FerrisTube leaves alone.", to.display()),
        Why::NotOurs => format!("{place}. FerrisTube didn't make this."),
        Why::Other => format!("{place}. It couldn't be deleted."),
    }
    .into()
}

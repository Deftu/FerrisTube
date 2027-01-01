use std::path::Path;

use gpui::SharedString;

// All words of the window. Each is a whole sentence or a whole name, and `{...}` is a place that gets filled in, so a
// language can put it wherever it belongs.
pub struct Words {
    pub install: &'static str,
    pub install_text: &'static str,
    pub install_button: &'static str,
    pub change_folder: &'static str,
    pub choose_folder: &'static str,
    pub desktop_shortcut: &'static str,
    pub free_software: &'static str,
    pub license: &'static str,

    pub installing: &'static str,
    pub updating: &'static str,
    pub updating_any: &'static str,
    pub updating_text: &'static str,
    pub repairing: &'static str,
    pub removing: &'static str,
    pub copying_percent: &'static str,
    pub setting_up_percent: &'static str,
    pub starting_percent: &'static str,
    pub finishing_percent: &'static str,
    pub checking_percent: &'static str,
    pub removing_percent: &'static str,
    pub going_back_text: &'static str,
    pub going_back: &'static str,
    pub cancelling: &'static str,

    pub installed: &'static str,
    pub installed_text: &'static str,
    pub updated: &'static str,
    pub updated_text: &'static str,
    pub repaired: &'static str,
    pub repaired_text: &'static str,
    pub nothing_broken: &'static str,

    pub didnt_start: &'static str,
    pub went_back_text: &'static str,

    pub already_installed: &'static str,
    pub repair_text: &'static str,
    pub check_text: &'static str,
    pub older: &'static str,
    pub older_text: &'static str,
    pub newer: &'static str,
    pub newer_text: &'static str,

    pub remove: &'static str,
    pub remove_text: &'static str,
    pub remove_only_program: &'static str,
    pub delete_settings: &'static str,
    pub delete_settings_size: &'static str,
    pub delete_videos: &'static str,
    pub delete_videos_size: &'static str,
    pub removed: &'static str,
    pub nothing_left: &'static str,
    pub kept_both: &'static str,
    pub kept_settings: &'static str,
    pub kept_videos: &'static str,
    pub own_stays: &'static str,
    pub videos_away: &'static str,
    pub stuck: &'static str,
    pub stuck_open: &'static str,
    pub stuck_away: &'static str,
    pub stuck_refused: &'static str,
    pub stuck_link: &'static str,
    pub stuck_other: &'static str,
    pub firewall_left: &'static str,
    pub rule_stayed: &'static str,

    pub found_both: &'static str,
    pub found_settings: &'static str,
    pub found_videos: &'static str,
    pub delete_found: &'static str,
    pub ask_delete: &'static str,
    pub ask_both: &'static str,
    pub ask_settings: &'static str,
    pub ask_videos: &'static str,
    pub deleting: &'static str,
    pub deleting_percent: &'static str,
    pub delete_failed: &'static str,
    pub delete_problem: &'static str,
    pub partly_deleted: &'static str,

    pub install_failed: &'static str,
    pub update_failed: &'static str,
    pub repair_failed: &'static str,
    pub remove_failed: &'static str,
    pub cant_install: &'static str,
    pub old_windows: &'static str,
    pub no_room: &'static str,
    pub folder_refused: &'static str,
    pub folder_not_empty: &'static str,
    pub still_running: &'static str,
    pub other_setup: &'static str,
    pub blocked: &'static str,
    pub damaged: &'static str,
    pub needs_full_setup: &'static str,
    pub after_restart: &'static str,
    pub crashed: &'static str,
    pub other_problem: &'static str,

    pub update_button: &'static str,
    pub repair_button: &'static str,
    pub remove_button: &'static str,
    pub delete_now_button: &'static str,
    pub delete_button: &'static str,
    pub folder_button: &'static str,
    pub rule_button: &'static str,
    pub open_button: &'static str,
    pub close_button: &'static str,
    pub cancel_button: &'static str,
    pub log_button: &'static str,
    pub again_button: &'static str,
    pub download_button: &'static str,

    pub gigabytes: &'static str,
    pub megabytes: &'static str,
}

pub const ENGLISH: Words = Words {
    install: "Install FerrisTube",
    install_text: "Only for your account. You don't need to be an administrator.",
    install_button: "Install",
    change_folder: "Change",
    choose_folder: "Install here",
    desktop_shortcut: "Add a shortcut to the desktop",
    free_software: "Free software.",
    license: "License",

    installing: "Installing FerrisTube",
    updating: "Updating to {version}",
    updating_any: "Updating FerrisTube",
    updating_text: "FerrisTube opens again when this is finished.",
    repairing: "Repairing FerrisTube",
    removing: "Removing FerrisTube",
    copying_percent: "Copying files, {percent}%",
    setting_up_percent: "Setting up, {percent}%",
    starting_percent: "Starting FerrisTube, {percent}%",
    finishing_percent: "Almost done, {percent}%",
    checking_percent: "Checking files, {percent}%",
    removing_percent: "Removing files, {percent}%",
    going_back_text: "The new version didn't start, so you get the old one back.",
    going_back: "Putting the old version back",
    cancelling: "Cancelling",

    installed: "FerrisTube is installed",
    installed_text: "You'll find it in the Start menu.",
    updated: "FerrisTube is up to date",
    updated_text: "You have {version} now.",
    repaired: "FerrisTube is repaired",
    repaired_text: "Your settings and videos are still here.",
    nothing_broken: "All program files are fine",

    didnt_start: "{version} didn't start",
    went_back_text: "You have {version} again, with all your settings.",

    already_installed: "FerrisTube is already installed",
    repair_text: "If something's broken, repairing replaces the program files. Your settings and videos stay.",
    check_text: "If something's broken, repairing checks the program files. Your settings and videos stay.",
    older: "Update FerrisTube",
    older_text: "You have {from}, and this is {to}. Your settings and videos stay.",
    newer: "You have a newer version already",
    newer_text: "{version} is installed, so there's nothing to do here.",

    remove: "Remove FerrisTube?",
    remove_text: "Your settings and videos stay on this PC, unless you delete them too:",
    remove_only_program: "There are no settings or videos of it on this PC.",
    delete_settings: "Delete my settings, search history and sign-in",
    delete_settings_size: "Delete my settings, search history and sign-in ({size})",
    delete_videos: "Delete my downloaded videos",
    delete_videos_size: "Delete my downloaded videos ({size})",
    removed: "FerrisTube is removed",
    nothing_left: "Nothing is left on this PC.",
    kept_both: "Still here: your settings and sign-in ({settings}), and your videos ({videos}).",
    kept_settings: "Still here: your settings and sign-in ({size}).",
    kept_videos: "Still here: your videos ({size}).",
    own_stays: "Exported videos and screenshots are yours and stay.",
    videos_away: "Your videos are on {drive}, which isn't connected.",
    stuck: "These are still here:",
    stuck_open: "{place} ({size}). Another program has it open.",
    stuck_away: "{place}. This drive isn't connected.",
    stuck_refused: "{place} ({size}). Windows didn't allow deleting it.",
    stuck_link: "{place}. It leads to another folder, which FerrisTube leaves alone.",
    stuck_other: "{place} ({size}). It couldn't be deleted.",
    firewall_left: "Windows' firewall still has a rule for FerrisTube. Removing it needs an administrator.",
    rule_stayed: "The firewall rule is still there.",

    found_both: "Your settings and videos from before are still here ({size}). FerrisTube will use them.",
    found_settings: "Your settings from before are still here ({size}). FerrisTube will use them.",
    found_videos: "Your videos from before are still here ({size}). FerrisTube will use them.",
    delete_found: "Delete them",
    ask_delete: "Delete your data?",
    ask_both: "This deletes your settings, search history, sign-in and {size} of videos. You can't undo it.",
    ask_settings: "This deletes your settings, search history and sign-in. You can't undo it.",
    ask_videos: "This deletes {size} of videos. You can't undo it.",
    deleting: "Deleting your data",
    deleting_percent: "Deleting files, {percent}%",
    delete_failed: "Not everything was deleted",
    delete_problem: "Something went wrong. You can try again.",
    partly_deleted: "Some of it couldn't be deleted. Another program may have it open.",

    install_failed: "FerrisTube wasn't installed",
    update_failed: "FerrisTube wasn't updated",
    repair_failed: "FerrisTube wasn't repaired",
    remove_failed: "FerrisTube wasn't removed",
    cant_install: "FerrisTube can't be installed here",
    old_windows: "FerrisTube needs Windows 10, version 1809 or later.",
    no_room: "There isn't enough room. FerrisTube needs {size}.",
    folder_refused: "Windows won't let FerrisTube use this folder. Choose another one.",
    folder_not_empty: "This folder has other files in it. Choose an empty one.",
    still_running: "FerrisTube is still open. Close it, then try again.",
    other_setup: "Another FerrisTube setup is already open. Finish that one first.",
    blocked: "Windows didn't let FerrisTube start. Smart App Control may have blocked it.",
    damaged: "This setup file is damaged. Download it again.",
    needs_full_setup: "Some program files are missing or broken. The full setup can replace them.",
    after_restart: "Another program is using one of the files. Restart your PC, and Windows finishes the rest.",
    crashed: "Setup stopped in the middle. Open it again to finish.",
    other_problem: "Something went wrong. Everything is as it was before.",

    update_button: "Update",
    repair_button: "Repair",
    remove_button: "Remove",
    delete_now_button: "Delete them now",
    delete_button: "Delete",
    folder_button: "Show folder",
    rule_button: "Remove the rule",
    open_button: "Open FerrisTube",
    close_button: "Close",
    cancel_button: "Cancel",
    log_button: "What happened?",
    again_button: "Try again",
    download_button: "Download",

    gigabytes: "{number} GB",
    megabytes: "{number} MB",
};

const MAY_BREAK: char = '\u{200b}';
const MEGABYTE: f64 = 1024.0 * 1024.0;
const GIGABYTE: f64 = 1024.0 * MEGABYTE;

impl Words {
    pub fn size(&self, bytes: u64) -> String {
        let bytes = bytes as f64;
        if bytes >= GIGABYTE {
            fill(self.gigabytes, "number", &format!("{:.1}", bytes / GIGABYTE))
        } else {
            fill(self.megabytes, "number", &format!("{:.0}", (bytes / MEGABYTE).ceil().max(1.0)))
        }
    }
}

// A long path may go on in a new line after each of its folders.
pub fn path(place: &Path) -> String {
    place.display().to_string().replace('\\', &format!("\\{MAY_BREAK}"))
}

// A screen reader would stumble over the places where a line may break.
pub fn spoken(text: &SharedString) -> SharedString {
    if text.contains(MAY_BREAK) { text.replace(MAY_BREAK, "").into() } else { text.clone() }
}

pub fn fill(text: &str, place: &str, value: &str) -> String {
    text.replace(&format!("{{{place}}}"), value)
}

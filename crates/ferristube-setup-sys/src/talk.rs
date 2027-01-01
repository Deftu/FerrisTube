use std::path::{Path, PathBuf};

use futures::channel::mpsc::UnboundedSender;

/// What the window opens with. Worked out before it opens, so it has to be quick.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Opening {
    Install {
        folder: PathBuf,
    },
    /// The same version is there. Without files of its own, this setup can only compare the program's files.
    Again {
        version: String,
        has_files: bool,
    },
    /// Somebody opened the setup over an older version.
    Older {
        from: String,
        to: String,
    },
    Newer {
        installed: String,
    },
    /// The app started this. It begins by itself.
    Update {
        to: String,
    },
    Remove,
    /// Begins by itself, and closes by itself at every end.
    AtOnce(Job),
    Cannot(Problem),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Job {
    Install {
        folder: PathBuf,
        desktop_shortcut: bool,
    },
    Update,
    Repair,
    Remove {
        settings: bool,
        videos: bool,
    },
    /// Only data, also when the program is long gone. It can't be cancelled, and ends with `End::Removed`.
    DeleteData {
        settings: bool,
        videos: bool,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Chapter {
    Copying,
    SettingUp,
    Starting,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Told {
    /// From 0 to 1 within the chapter. Chapters only go forward.
    Progress { chapter: Chapter, done: f32 },
    /// Nothing can be cancelled from here on.
    TooLate,
    /// The new version's window is on the screen. This one hides, while the engine goes on watching.
    AppIsThere,
    /// The new version didn't start, and the old one is being put back.
    GoingBack,
    /// The last word, exactly one for each job.
    Ended(End),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum End {
    Done,
    /// The program is completely gone, and this is what is left then.
    Removed(Left),
    WentBack {
        failed: String,
        kept: String,
    },
    Cancelled,
    /// Everything is as it was before.
    Failed(Problem),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Problem {
    OldWindows,
    NoRoom {
        needed: u64,
    },
    FolderRefused,
    FolderNotEmpty,
    StillRunning,
    OtherSetup,
    /// Windows refused to start the app.
    Blocked,
    /// The setup's own files.
    Damaged,
    /// Some of the program's files are broken, and this setup has none to replace them.
    NeedsFullSetup,
    /// The engine stopped without a last word. Only the window says this.
    Crashed,
    /// Something holds a file, and Windows finishes the job after a restart.
    AfterRestart,
    Other,
}

/// What is on this computer besides the program.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Left {
    /// The bytes of settings, search history and sign-in, or nothing if there are none.
    pub settings: Option<u64>,
    pub videos: Option<Videos>,
    /// Exported videos or screenshots, which always stay.
    pub own: bool,
    /// What couldn't be deleted. Empty before a removal.
    pub stuck: Vec<Stuck>,
    /// Windows' firewall has a rule that only an administrator can remove.
    pub firewall: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Videos {
    Here(u64),
    DriveMissing(PathBuf),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Stuck {
    pub place: PathBuf,
    pub bytes: u64,
    pub count: u32,
    pub why: Why,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Why {
    Open,
    DriveMissing,
    Refused,
    LeadsElsewhere,
    Other,
}

pub trait Engine: Send + Sync + 'static {
    fn opening(&self) -> Opening;
    /// Blocks. Gives back the folder that is used for the one that somebody chose: that one, or one in it.
    fn check_folder(&self, chosen: &Path) -> Result<PathBuf, Problem>;
    /// Blocks. What is there now. Asked before something is installed or removed.
    fn left(&self) -> Left;
    /// Comes back at once, and works beside the window.
    fn start(&self, job: Job, told: UnboundedSender<Told>);
    /// Only does something before `Told::TooLate`. Ends with `End::Cancelled` then.
    fn cancel(&self);
    fn open_app(&self) -> Result<(), Problem>;
    fn show_log(&self);
    fn show_folder(&self, place: &Path);
    /// Blocks. Windows asks for an administrator.
    fn remove_firewall_rule(&self) -> Result<(), Problem>;
}

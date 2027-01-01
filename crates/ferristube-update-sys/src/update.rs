use std::ffi::OsString;
use std::path::Path;
use std::sync::{Mutex, PoisonError};

use ferristube_update::{TakenBack, Version};

#[cfg(target_os = "linux")]
use crate::linux as system;
#[cfg(target_os = "macos")]
use crate::macos as system;
#[cfg(windows)]
use crate::windows as system;

// A new version that only has to be put in the place of the running one.
pub struct Update {
    ready: system::Ready,
}

// What a start finds.
pub enum Waiting<T> {
    Nothing,
    // An update was cut off and is undone. Whoever has read the settings before has to read them again.
    SettingsBack,
    // One that waited couldn't be put in, and is gone.
    Failed(TakenBack),
    // The new version is being put in right now, and opens afterwards. This program has to end.
    Busy,
    Ready(T),
}

impl<T> Waiting<T> {
    pub(crate) fn map<U>(self, change: impl FnOnce(T) -> U) -> Waiting<U> {
        match self {
            Self::Nothing => Waiting::Nothing,
            Self::SettingsBack => Waiting::SettingsBack,
            Self::Failed(taken_back) => Waiting::Failed(taken_back),
            Self::Busy => Waiting::Busy,
            Self::Ready(ready) => Waiting::Ready(change(ready)),
        }
    }
}

pub struct Finish<'a> {
    // The file, which goes back together with the old version.
    pub settings: &'a Path,
    // For the next start.
    pub arguments: Vec<OsString>,
    // Whether that start should show no window. Where a setup makes it, this is all that it hands on.
    pub is_hidden: bool,
    // Called right before that start, which would otherwise hand its link to this program and end.
    pub let_go: Box<dyn FnOnce() + 'a>,
}

static AT_EXIT: Mutex<Option<(Update, Vec<OsString>)>> = Mutex::new(None);

impl Update {
    pub(crate) fn new(ready: system::Ready) -> Self {
        Self { ready }
    }

    // The program has to end now, and `take` gives this back once everything is saved.
    pub fn finish_at_exit(self, arguments: Vec<OsString>) {
        *AT_EXIT.lock().unwrap_or_else(PoisonError::into_inner) = Some((self, arguments));
    }

    // With the arguments for the next start.
    pub fn take() -> Option<(Self, Vec<OsString>)> {
        AT_EXIT.lock().unwrap_or_else(PoisonError::into_inner).take()
    }

    // Leaves it for the next start, where `waiting` finds it.
    pub fn keep(self) {
        system::keep(self.ready);
    }

    // To be called at a usual start, once this is the only running program. Also clears up after an update that was
    // cut off. Not newer than the running version means that somebody else has brought that already.
    // `folder` is where packages are loaded to, and `settings` is the same file as in `Finish`.
    pub fn waiting(folder: &Path, settings: &Path, running: &Version) -> Waiting<Self> {
        system::waiting(folder, settings, running).map(Self::new)
    }

    // Puts it in, starts it and waits until it runs well, up to two minutes. If it crashes, the old version comes back and
    // is started instead. The window has to be gone and everything saved. End the program afterwards.
    pub fn finish(self, finish: Finish<'_>) {
        system::finish(self.ready, finish);
    }
}

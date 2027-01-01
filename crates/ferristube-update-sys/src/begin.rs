#[cfg(windows)]
use std::env::current_exe;
use std::env::var_os;
use std::fs::{OpenOptions, read_to_string, remove_file};
use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use ferristube_update::{TakenBack, Version, Why};

// Whoever put an update in names a file with one of these. Programs that this one starts get them too, so a file counts
// only once. They aren't arguments, because those can come from a link of a stranger.
pub(crate) const SIGN: &str = "FERRISTUBE_SIGN";
pub(crate) const WENT_BACK: &str = "FERRISTUBE_WENT_BACK";
// The system didn't let the new version take the place of this one.
pub(crate) const REFUSED: &str = "FERRISTUBE_REFUSED";
pub(crate) const WELL: &str = "well";
pub(crate) const PASSED: &str = "passed";
// The setup writes them too.
const WORDS: [(Why, &str); 3] =
    [(Why::DidntStart, "didnt-start"), (Why::NoSetup, "no-setup"), (Why::NotReplaced, "not-replaced")];

static WAS_REFUSED: AtomicBool = AtomicBool::new(false);

pub enum Begin {
    Usual,
    // The first start of a new version. Somebody waits to hear that it runs.
    Updated(Sign),
    // Another version was put in without success, and this one runs again.
    WentBack(Note),
}

pub struct Note {
    taken_back: TakenBack,
    // Nothing if it couldn't be written, so that the variable itself has the text.
    file: Option<PathBuf>,
    // A setup that went back waits for the file to go. As long as it's there, it tells the person itself.
    is_awaited: bool,
}

impl Note {
    fn read(file: PathBuf, is_awaited: bool) -> Option<Self> {
        let message = read_to_string(&file).ok()?;
        Self::parse(&message, Some(file), is_awaited)
    }

    fn parse(message: &str, file: Option<PathBuf>, is_awaited: bool) -> Option<Self> {
        let mut lines = message.lines().map(str::trim);
        let version = Version::parse(lines.next().unwrap_or_default());
        let version = version.inspect_err(|error| log::warn!("which version couldn't be installed: {error}")).ok()?;
        let word = lines.next();
        let why = WORDS.iter().find(|(_, known)| word == Some(known)).map(|(why, _)| *why);
        // One that refused has ended already.
        let is_awaited = is_awaited && why != Some(Why::NoSetup);
        Some(Self { taken_back: TakenBack { version, why }, file, is_awaited })
    }

    // Takes over telling the person. Without a reason in what it gives back, the setup does that. `path` is where
    // `TakenBack` keeps it until they know.
    pub fn take(self, path: &Path) -> TakenBack {
        let Self { mut taken_back, file, is_awaited } = self;
        let remove = || file.as_ref().map_or(Ok(()), remove_file);
        if !is_awaited {
            taken_back.why.get_or_insert(Why::Unknown);
            if let Err(error) = taken_back.keep(path) {
                log::error!("only this start tells of the failed update: {error}");
            }
            if let Err(error) = remove() {
                log::warn!("deleting the note of a failed update: {error}");
            }
        } else if taken_back.why.is_some()
            && let Err(error) = taken_back.keep(path).and_then(|()| remove())
        {
            log::error!("the person hears of the failed update from the setup: {error}");
            // Or they would hear it from both.
            TakenBack::forget(path);
            taken_back.why = None;
        }
        taken_back
    }
}

pub fn begin() -> Begin {
    if let Some(file) = var_os(REFUSED)
        && remove_file(file).is_ok()
    {
        WAS_REFUSED.store(true, Ordering::Relaxed);
    }
    if let Some(note) = var_os(WENT_BACK).and_then(|value| {
        Note::read(value.clone().into(), cfg!(windows)).or_else(|| Note::parse(value.to_str()?, None, false))
    }) {
        return Begin::WentBack(note);
    }
    match var_os(SIGN).map(PathBuf::from) {
        Some(file) if !file.exists() && file.parent().is_some_and(Path::is_dir) => {
            Begin::Updated(Sign { file: file.into(), is_drawn: Arc::default() })
        }
        // Last, as somebody waits for the sign of a new version, even if an old note is still there.
        _ => left_over().and_then(|file| Note::read(file, false)).map_or(Begin::Usual, Begin::WentBack),
    }
}

// Where the setup leaves its note. If the computer went down in between, no variable says so, and nobody waits.
#[cfg(windows)]
fn left_over() -> Option<PathBuf> {
    Some(current_exe().ok()?.with_file_name("went-back"))
}

#[cfg(not(windows))]
fn left_over() -> Option<PathBuf> {
    None
}

// Whether that happened right before this start.
#[cfg(target_os = "macos")]
pub(crate) fn was_refused() -> bool {
    WAS_REFUSED.load(Ordering::Relaxed)
}

// What the file of `WENT_BACK` says.
pub(crate) fn message(version: &str, why: Why) -> String {
    let word = WORDS.iter().find(|(known, _)| *known == why).map_or("", |(_, word)| word);
    format!("{version}\n{word}\n")
}

// Tells the one who waits that they aren't needed any more.
#[derive(Clone)]
pub struct Sign {
    file: Arc<Path>,
    is_drawn: Arc<AtomicBool>,
}

impl Sign {
    // The window shows something, or is meant to stay hidden.
    pub fn drawn(&self) {
        self.is_drawn.store(true, Ordering::Relaxed);
    }

    // After a while, and at an orderly end. Before `drawn`, it does nothing and says so.
    pub fn give(&self) -> bool {
        let is_drawn = self.is_drawn.load(Ordering::Relaxed);
        if is_drawn {
            self.write(WELL);
        }
        is_drawn
    }

    // Another copy of the program was running already and shows itself instead.
    pub fn passed_on(&self) {
        self.write(PASSED);
    }

    fn write(&self, word: &str) {
        let file = OpenOptions::new().write(true).create_new(true).open(&self.file);
        match file.and_then(|mut file| file.write_all(word.as_bytes())) {
            Err(error) if !matches!(error.kind(), ErrorKind::AlreadyExists | ErrorKind::NotFound) => {
                log::warn!("saying that this version runs: {error}");
            }
            _ => {}
        }
    }
}

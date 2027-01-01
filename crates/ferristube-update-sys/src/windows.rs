use std::env::current_exe;
use std::ffi::{OsStr, OsString};
use std::fs::{File, OpenOptions, metadata, read, remove_file, write};
use std::io::{Error, ErrorKind, Result as IoResult};
use std::os::windows::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

use ferristube_update::{ByHand, Kind, Package, Problem, ProblemKind, TakenBack, Version, Why};
use serde::{Deserialize, Serialize};
use serde_json::{from_slice, to_vec};
use windows_registry::{CURRENT_USER, LOCAL_MACHINE};

use crate::begin::{REFUSED, SIGN, WENT_BACK, message as went_back};
use crate::copy::{Copy, marker};
use crate::update::{Finish, Waiting};

const INSTALLED: &str =
    r"Software\Microsoft\Windows\CurrentVersion\Uninstall\{8D72465A-74B7-46D6-93B8-B55E65F392D3}_is1";
const WINDOWS: &str = r"SOFTWARE\Microsoft\Windows NT\CurrentVersion";
// More than the new version takes, which goes into the place of this one file by file.
const ROOM: u64 = 500 << 20;
// Others may read the file, but not change or replace it.
const FILE_SHARE_READ: u32 = 1;
const FILE_IN_USE: i32 = 32;
const NOTE: &str = "next-start.json";
// The setup works as long as this is there and nobody can write into the file that it names.
const BUSY: &str = "being-put-in.json";
// A setup that hangs mustn't keep the app from opening for ever.
const LONGEST: Duration = Duration::from_secs(600);
// The same as the desktop app's, beside the settings.
const FAILED: &str = "failed-update.json";

pub enum Place {
    Installed,
    Portable,
    // Where this program may change nothing.
    Fixed,
}

// The new version's setup, which does all the rest once this program has ended, and opens it again.
pub struct Ready {
    setup: PathBuf,
    package: Package,
    version: Version,
    // Keeps the file as it was checked.
    _held: File,
}

// For the next start, beside the setup.
#[derive(Serialize, Deserialize)]
struct Note {
    version: String,
    file: String,
    size: u64,
    sha256: [u8; 32],
}

pub fn find() -> Option<Copy> {
    let place = here()?;
    // There are no packages for other processors.
    let can_install = cfg!(target_arch = "x86_64") && matches!(place, Place::Installed);
    let kind = can_install.then_some(Kind::WindowsSetup);
    let by_hand = matches!(place, Place::Portable).then_some(ByHand::Download);
    Some(Copy { kind, system: system().unwrap_or_default(), room_to_install: ROOM, by_hand, place })
}

fn here() -> Option<Place> {
    let folder = current_exe().ok()?.parent()?.to_owned();
    match &*marker(&folder)? {
        // A copy of the installed folder isn't what the setup would replace.
        "setup" => Some(if is_installed_in(&folder) { Place::Installed } else { Place::Fixed }),
        "zip" => Some(Place::Portable),
        other => {
            log::warn!("this copy says that it's from {other:?}");
            None
        }
    }
}

fn is_installed_in(folder: &Path) -> bool {
    let entry = CURRENT_USER.open(INSTALLED).and_then(|entry| entry.get_string("InstallLocation"));
    let is_same = |other: &Path| Some(other.canonicalize().ok()? == folder.canonicalize().ok()?);
    entry.is_ok_and(|other| is_same(Path::new(&other)).unwrap_or(false))
}

fn system() -> Option<String> {
    let windows = LOCAL_MACHINE.open(WINDOWS).ok()?;
    let (major, minor) =
        (windows.get_u32("CurrentMajorVersionNumber").ok()?, windows.get_u32("CurrentMinorVersionNumber").ok()?);
    Some(format!("{major}.{minor}.{}", windows.get_string("CurrentBuildNumber").ok()?))
}

pub fn prepare(place: &Place, package: &Package, file: &Path, version: &Version) -> Result<Ready, Problem> {
    if !matches!(place, Place::Installed) {
        return Err(Problem::new(ProblemKind::Disk, "this copy can't replace itself"));
    }
    let held = OpenOptions::new().read(true).share_mode(FILE_SHARE_READ).open(file).map_err(Problem::disk)?;
    package.open(file)?;
    Ok(Ready { setup: file.to_owned(), package: package.clone(), version: version.clone(), _held: held })
}

impl Ready {
    // Writes down what this is, in a file with this name beside the setup.
    fn note(&self, name: &str) -> IoResult<PathBuf> {
        let Package { file: _, size, sha256 } = self.package;
        let file = self.setup.file_name().and_then(|name| name.to_str()).ok_or(ErrorKind::InvalidFilename)?;
        let note = Note { version: self.version.to_string(), file: file.to_owned(), size, sha256 };
        let path = self.setup.with_file_name(name);
        write(&path, to_vec(&note)?)?;
        Ok(path)
    }
}

pub fn keep(ready: Ready) {
    if let Err(error) = ready.note(NOTE) {
        log::error!("keeping an update for the next start: {error}");
    }
}

pub fn waiting(folder: &Path, _: &Path, running: &Version) -> Waiting<Ready> {
    if is_busy(folder, running) {
        return Waiting::Busy;
    }
    kept(folder, running).map_or(Waiting::Nothing, Waiting::Ready)
}

// Somebody opens the old version while the setup replaces its files. The new one can be open before the setup has ended.
fn is_busy(folder: &Path, running: &Version) -> bool {
    let path = folder.join(BUSY);
    let Ok(bytes) = read(&path) else { return false };
    let began = metadata(&path).and_then(|note| note.modified());
    let is_recent = began.is_ok_and(|began| began.elapsed().is_ok_and(|time| time < LONGEST));
    let is_busy = from_slice::<Note>(&bytes).is_ok_and(|note| {
        let is_newer = Version::parse(&note.version).is_ok_and(|version| version.cmp_precedence(running).is_gt());
        let opened = OpenOptions::new().write(true).open(folder.join(&note.file));
        is_recent && is_newer && opened.is_err_and(|error| error.raw_os_error() == Some(FILE_IN_USE))
    });
    if !is_busy && let Err(error) = remove_file(&path) {
        log::warn!("forgetting that an update goes on: {error}");
    }
    is_busy
}

fn kept(folder: &Path, running: &Version) -> Option<Ready> {
    let path = folder.join(NOTE);
    let bytes = match read(&path) {
        Ok(bytes) => bytes,
        Err(error) => {
            if error.kind() != ErrorKind::NotFound {
                log::warn!("reading which update waits: {error}");
            }
            return None;
        }
    };
    // It counts once, so that a setup that can't begin doesn't keep the app from starting.
    if let Err(error) = remove_file(&path) {
        log::warn!("an update has to wait longer: {error}");
        return None;
    }
    let ready = || {
        let Note { version, file, size, sha256 } = from_slice(&bytes).map_err(Error::from).map_err(Problem::disk)?;
        let version = Version::parse(&version).map_err(|error| Problem::new(ProblemKind::Disk, error.to_string()))?;
        if Path::new(&file).file_name() != Some(file.as_ref()) {
            return Err(Problem::new(ProblemKind::Disk, format!("{file} isn't a plain name")));
        }
        if !version.cmp_precedence(running).is_gt() {
            return Ok(None);
        }
        let path = folder.join(&file);
        let Some(place) = here() else { return Ok(None) };
        prepare(&place, &Package { file, size, sha256 }, &path, &version).map(Some)
    };
    ready().unwrap_or_else(|problem| {
        log::warn!("an update that waited can't be put in: {problem}");
        None
    })
}

// Inno Setup gives no answer that anybody could wait for, as it replaces this very program. So the update counts as failed
// until a start of the new version finds out that it isn't.
fn start_setup(ready: &Ready, finish: &Finish<'_>) -> IoResult<()> {
    TakenBack { version: ready.version.clone(), why: Some(Why::NotReplaced) }
        .keep(&finish.settings.with_file_name(FAILED))?;
    let note = ready.note(BUSY)?;
    let option = |name: &str, value: &OsStr| {
        let mut option = OsString::from(format!("/{name}="));
        option.push(value);
        option
    };
    let mut command = Command::new(&ready.setup);
    // Otherwise nothing would be on the screen for a while. Only the progress shows, and asks nothing.
    command.arg(if finish.is_hidden { "/VERYSILENT" } else { "/SILENT" });
    // The last one is for a start of this version that Windows hasn't finished yet, which can't be asked to end.
    command.args(["/SUPPRESSMSGBOXES", "/NORESTART", "/NOCANCEL", "/FORCECLOSEAPPLICATIONS"]);
    command.arg(option("LOG", ready.setup.with_file_name("setup.log").as_os_str()));
    command.arg(option("NOTE", note.as_os_str()));
    if let Some(hidden) = finish.arguments.first().filter(|_| finish.is_hidden) {
        command.arg(option("START", hidden));
    }
    // The app that it opens gets these from it.
    command.env_remove(SIGN).env_remove(REFUSED).env_remove(WENT_BACK);
    command.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn()?;
    Ok(())
}

pub fn finish(ready: Ready, finish: Finish<'_>) {
    log::info!("starting the setup of FerrisTube {}", ready.version);
    let Err(error) = start_setup(&ready, &finish) else { return };
    log::error!("starting the setup of {}: {error}", ready.version);
    // Nothing has changed, and the window is gone. So this version opens again and tells the person.
    (finish.let_go)();
    let message = ready.setup.with_file_name("went-back");
    let text = went_back(&ready.version.to_string(), Why::NoSetup);
    let message = match write(&message, &text) {
        Ok(()) => message.into_os_string(),
        Err(error) => {
            log::error!("saying what happened in a file: {error}");
            text.into()
        }
    };
    let start = || {
        let mut command = Command::new(current_exe()?);
        command.args(finish.arguments).env_remove(SIGN).env_remove(REFUSED).env(WENT_BACK, message);
        command.spawn()
    };
    if let Err(error) = start() {
        log::error!("opening this version again: {error}");
    }
}

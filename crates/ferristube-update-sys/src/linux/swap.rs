use std::ffi::{OsStr, OsString};
use std::fs::{File, create_dir_all, hard_link, metadata, remove_dir_all, remove_file, rename, write};
use std::io::{Error, Result as IoResult};
use std::path::{Path, PathBuf};
use std::process::{Child, Command};
use std::time::Duration;

use ferristube_update::{Package, Problem, ProblemKind, Version, Why};
use fs4::available_space;

use super::place::Place;
use super::unpack::{items, unpack, unpacked_size, write as write_file};
use crate::begin::{REFUSED, SIGN, WENT_BACK, message as went_back};
use crate::plan::{Item, Plan, Stage};
use crate::update::{Finish, Waiting};
use crate::watch::{End, watch};
use crate::work::{KEPT_FREE, SETTINGS, ignore_missing, is_there, keep_settings, lock, put_settings_back};

// What an AppImage tells its program. The next one brings its own.
const OF_IMAGE: [&str; 4] = ["APPIMAGE", "APPDIR", "ARGV0", "OWD"];

// Has the new version unpacked in `work/new`. What it replaces goes to `work/previous`.
pub struct Ready {
    root: PathBuf,
    work: PathBuf,
    program: PathBuf,
    plan: Plan,
    // As long as it's held, nobody else touches `work`. The system lets go of it when this program ends.
    _lock: File,
}

impl Ready {
    pub fn prepare(place: &Place, package: &Package, file: &Path, version: &Version) -> Result<Self, Problem> {
        let (Some(root), Some(work), Some(program)) = (place.root(), place.work(), place.program()) else {
            return Err(Problem::new(ProblemKind::Disk, "this copy can't replace itself"));
        };
        let mut file = package.open(file)?;
        let lock = lock(&work).map_err(Problem::disk)?;
        clear_up(root, &work, None).map_err(Problem::disk)?;

        let needed = match place {
            Place::Folder(_) => unpacked_size(&mut file).map_err(Problem::disk)?,
            _ => package.size,
        };
        let needed = needed.saturating_add(KEPT_FREE);
        // Some drives don't say. A write that doesn't fit still fails cleanly.
        if let Ok(free) = available_space(root)
            && free < needed
        {
            let kind = ProblemKind::NoRoom { missing: Some(needed - free) };
            return Err(Problem::new(kind, format!("{free} bytes are free, {needed} are needed")));
        }
        let unpacked = Self::unpack(place, file, root, &work, &program, version);
        let plan = unpacked.inspect_err(|_| empty(&work)).map_err(Problem::disk)?;
        Ok(Self { root: root.to_owned(), work, program, plan, _lock: lock })
    }

    fn unpack(
        place: &Place,
        mut file: File,
        root: &Path,
        work: &Path,
        program: &Path,
        version: &Version,
    ) -> IoResult<Plan> {
        let new = work.join("new");
        create_dir_all(&new)?;
        if let Place::Folder(_) = place {
            unpack(file, &new)?;
        } else {
            write_file(&mut file, &new.join(program), mode(&root.join(program))?)?;
        }
        let mut paths = items(&new)?;
        // While the program is the old one, the next start can still undo everything.
        paths.sort_by_key(|path| path == program);
        if paths.last().is_none_or(|last| last != program) {
            return Err(Error::other("the package has no program"));
        }
        let items = paths.into_iter().map(|path| Item { was_there: root.join(&path).exists(), path });
        let mut plan = Plan { version: version.to_string(), stage: Stage::Ready, items: items.collect() };
        plan.enter(Stage::Ready, work)?;
        Ok(plan)
    }

    pub fn keep(mut self) {
        if let Err(error) = self.plan.enter(Stage::Kept, &self.work) {
            log::error!("keeping an update for the next start: {error}");
        }
    }

    pub fn waiting(place: &Place, settings: &Path, running: &Version) -> Waiting<Self> {
        let (Some(root), Some(work), Some(program)) = (place.root(), place.work(), place.program()) else {
            return Waiting::Nothing;
        };
        if !is_there(&work) {
            return Waiting::Nothing;
        }
        let lock = match lock(&work) {
            Ok(lock) => lock,
            Err(error) => {
                log::warn!("leaving an update alone: {error}");
                return Waiting::Nothing;
            }
        };
        if let Some(mut plan) = Plan::read(&work)
            && plan.stage == Stage::Kept
            && plan.is_newer_than(running)
        {
            // It counts once. Otherwise one that can't be put in would keep the app from starting again and again.
            return match plan.enter(Stage::Ready, &work) {
                Ok(()) => Waiting::Ready(Self { root: root.to_owned(), work, program, plan, _lock: lock }),
                Err(error) => {
                    log::error!("an update that waited can't be put in: {error}");
                    empty(&work);
                    plan.failed().map_or(Waiting::Nothing, Waiting::Failed)
                }
            };
        }
        let cleared = clear_up(root, &work, Some(settings));
        let removed = cleared.as_ref().map_or(Ok(()), |_| remove_dir_all(&work));
        if let Some(error) = cleared.as_ref().err().or(removed.as_ref().err()) {
            log::warn!("clearing up after an update: {error}");
        }
        if cleared.is_ok_and(|was_undone| was_undone) { Waiting::SettingsBack } else { Waiting::Nothing }
    }

    pub fn finish(mut self, finish: Finish<'_>, patience: Duration) {
        let Finish { settings, arguments, let_go, .. } = finish;
        let sign = self.work.join("sign");
        log::info!("putting FerrisTube {} in", self.plan.version);
        let put_in = self.put_in(settings);
        let_go();
        let why = if put_in.is_ok() { Why::DidntStart } else { Why::NotReplaced };
        let started = put_in.and_then(|()| self.start(&arguments, SIGN, sign.as_os_str()));
        let end = match started {
            Ok(mut child) => watch(&mut child, &sign, patience),
            Err(error) => {
                log::error!("putting the new version in: {error}");
                End::Crashed
            }
        };
        match end {
            End::Well => {
                log::info!("FerrisTube {} runs", self.plan.version);
                if let Err(error) = remove_dir_all(&self.work) {
                    log::warn!("deleting the old version: {error}");
                }
            }
            // The old version stays until the next start.
            End::Unclear => log::info!("FerrisTube {} doesn't say that it runs", self.plan.version),
            End::Crashed => {
                log::warn!("the old version comes back");
                self.go_back(settings, &arguments, why);
            }
        }
    }

    fn put_in(&mut self, settings: &Path) -> IoResult<()> {
        keep_settings(settings, &self.work)?;
        self.plan.enter(Stage::Moving, &self.work)?;
        let previous = self.work.join("previous");
        for item in &self.plan.items {
            replace(&self.root, &self.work.join("new"), &previous, item)?;
        }
        self.plan.enter(Stage::Moved, &self.work)
    }

    // Nothing in here may keep the old version from starting, least of all a full disk.
    fn go_back(&mut self, settings: &Path, arguments: &[OsString], why: Why) {
        if let Err(error) = self.plan.enter(Stage::Moving, &self.work) {
            log::error!("writing down that the old version comes back: {error}");
        }
        match undo(&self.root, &self.work, &self.plan) {
            Ok(()) => {
                // Gives room for what has to be written.
                drop_versions(&self.work);
                if let Err(error) = put_settings_back(settings, &self.work) {
                    log::error!("putting the settings of the old version back: {error}");
                }
                empty(&self.work);
            }
            Err(error) => log::error!("going back to the old version: {error}"),
        }
        let file = self.work.join("went-back");
        let text = went_back(&self.plan.version, why);
        let message = match write(&file, &text) {
            Ok(()) => file.into_os_string(),
            Err(error) => {
                log::error!("saying what happened in a file: {error}");
                text.into()
            }
        };
        if let Err(error) = self.start(arguments, WENT_BACK, &message) {
            log::error!("starting the old version again: {error}");
        }
    }

    fn start(&self, arguments: &[OsString], variable: &str, value: &OsStr) -> IoResult<Child> {
        let mut command = Command::new(self.root.join(&self.program));
        for name in OF_IMAGE.iter().chain(&[SIGN, WENT_BACK, REFUSED]) {
            command.env_remove(name);
        }
        command.args(arguments).env(variable, value).spawn()
    }
}

#[cfg(unix)]
fn mode(program: &Path) -> IoResult<u32> {
    use std::os::unix::fs::PermissionsExt;
    Ok(metadata(program)?.permissions().mode() & 0o777 | 0o100)
}

#[cfg(not(unix))]
fn mode(program: &Path) -> IoResult<u32> {
    metadata(program).map(|_| 0)
}

// Undoes what was left half done, and empties `work`. Says whether there was something to undo. The settings only go back at
// a start, as later the program writes them itself.
fn clear_up(root: &Path, work: &Path, settings: Option<&Path>) -> IoResult<bool> {
    let mut was_undone = false;
    if let Some(plan) = Plan::read(work)
        && plan.stage == Stage::Moving
    {
        log::warn!("the update to {} was cut off", plan.version);
        undo(root, work, &plan)?;
        if let Some(settings) = settings {
            put_settings_back(settings, work)?;
        }
        was_undone = true;
    }
    empty(work);
    Ok(was_undone)
}

// All but the lock. The plan goes first, as it's worth nothing without the files.
fn empty(work: &Path) {
    for name in ["plan.json", "plan.new", "sign", "went-back", "settings.partial", SETTINGS] {
        ignore_missing(remove_file(work.join(name)), name);
    }
    drop_versions(work);
}

fn drop_versions(work: &Path) {
    for name in ["new", "previous"] {
        ignore_missing(remove_dir_all(work.join(name)), name);
    }
}

fn replace(root: &Path, new: &Path, previous: &Path, item: &Item) -> IoResult<()> {
    let (place, new, previous) = (root.join(&item.path), new.join(&item.path), previous.join(&item.path));
    for folder in [place.parent(), previous.parent()].into_iter().flatten() {
        create_dir_all(folder)?;
    }
    // With a second name for the old file, there's always one in its place. Folders and some drives can't have that.
    if item.was_there && (place.is_dir() || hard_link(&place, &previous).is_err()) {
        rename(&place, &previous)?;
    }
    rename(new, place)
}

// Works from every step of `put_in`, and from every step of its own.
fn undo(root: &Path, work: &Path, plan: &Plan) -> IoResult<()> {
    for item in plan.items.iter().rev() {
        let (place, previous) = (root.join(&item.path), work.join("previous").join(&item.path));
        if item.was_there {
            // What isn't there was never moved, or is back already.
            if !previous.exists() {
                continue;
            }
            if place.is_dir() {
                remove_dir_all(&place)?;
            }
            rename(previous, place)?;
        } else if !work.join("new").join(&item.path).exists() {
            ignore_missing(if place.is_dir() { remove_dir_all(&place) } else { remove_file(&place) }, &item.path);
        }
    }
    Ok(())
}

use std::ffi::{CString, OsStr, OsString};
use std::fs::{File, remove_dir_all, remove_file, write};
use std::io::{Error, Result as IoResult};
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::Duration;

use ferristube_update::{Package, Problem, ProblemKind, Version, Why};
use fs4::available_space;

use super::bundle::{check, size, write_through};
use super::image::{Image, close};
use super::place::work;
use super::tools::{DITTO, OPEN, run};
use crate::begin::{REFUSED, SIGN, WENT_BACK, message as went_back};
use crate::plan::{Plan, Stage};
use crate::update::{Finish, Waiting};
use crate::watch::{End, watch};
use crate::work::{KEPT_FREE, SETTINGS, ignore_missing, is_there, keep_settings, lock, put_settings_back};

// In `work`. First the new version is there. Once the two have changed places, it's the old one.
const OTHER: &str = "FerrisTube.app";
const IMAGE: &str = "image";

pub struct Swap {
    app: PathBuf,
    work: PathBuf,
    plan: Plan,
    // As long as it's held, nobody else touches `work`. The system lets go of it when this program ends.
    _lock: File,
}

impl Swap {
    pub fn prepare(app: &Path, package: &Package, file: &Path, version: &Version) -> Result<Self, Problem> {
        package.open(file)?;
        let work = work(app);
        let lock = lock(&work).map_err(Problem::disk)?;
        empty(&work);
        let plan = Self::copy_out(&work, file, version).inspect_err(|_| empty(&work))?;
        Ok(Self { app: app.to_owned(), work, plan, _lock: lock })
    }

    fn copy_out(work: &Path, file: &Path, version: &Version) -> Result<Plan, Problem> {
        let other = work.join(OTHER);
        {
            let image = Image::open(file, work.join(IMAGE)).map_err(Problem::disk)?;
            let app = image.app().map_err(Problem::disk)?;
            let needed = size(&app).saturating_add(KEPT_FREE);
            // Some drives don't say. A write that doesn't fit still fails cleanly.
            if let Ok(free) = available_space(work)
                && free < needed
            {
                let kind = ProblemKind::NoRoom { missing: Some(needed - free) };
                return Err(Problem::new(kind, format!("{free} bytes are free, {needed} are needed")));
            }
            // Unlike a plain copy, it keeps links and signatures.
            run(Command::new(DITTO).arg(&app).arg(&other)).map_err(Problem::disk)?;
        }
        let mut plan = Plan { version: version.to_string(), stage: Stage::Ready, items: Vec::new() };
        let checked = check(&other, version).and_then(|()| write_through(&other));
        checked.and_then(|()| plan.enter(Stage::Ready, work)).map_err(Problem::disk)?;
        Ok(plan)
    }

    pub fn keep(mut self) {
        if let Err(error) = self.plan.enter(Stage::Kept, &self.work) {
            log::error!("keeping an update for the next start: {error}");
        }
    }

    // Both versions are always whole, so whatever was cut off, only the settings can be those of the other one.
    pub fn waiting(app: &Path, saved: &Path, running: &Version) -> Waiting<Self> {
        let work = work(app);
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
        let plan = Plan::read(&work).filter(|plan| plan.is_newer_than(running));
        let stage = plan.as_ref().map(|plan| plan.stage);
        if let Some(mut plan) = plan
            && stage == Some(Stage::Kept)
            && work.join(OTHER).is_dir()
        {
            // It counts once. Otherwise one that can't be put in would keep the app from starting again and again.
            return match plan.enter(Stage::Ready, &work) {
                Ok(()) => Waiting::Ready(Self { app: app.to_owned(), work, plan, _lock: lock }),
                Err(error) => {
                    log::error!("an update that waited can't be put in: {error}");
                    empty(&work);
                    plan.failed().map_or(Waiting::Nothing, Waiting::Failed)
                }
            };
        }
        // The old version runs, so the new one was never in place or is gone again. Its settings have to go too.
        let was_undone = stage == Some(Stage::Moving);
        if was_undone && let Err(error) = put_settings_back(saved, &work) {
            log::warn!("putting the settings back after an update, which the next start tries again: {error}");
            return Waiting::Nothing;
        }
        empty(&work);
        if let Err(error) = remove_dir_all(&work) {
            log::warn!("clearing up after an update: {error}");
        }
        if was_undone { Waiting::SettingsBack } else { Waiting::Nothing }
    }

    pub fn finish(mut self, finish: Finish<'_>, patience: Duration) {
        let Finish { settings, arguments, let_go, .. } = finish;
        let put_in = self.put_in(settings);
        let_go();
        if let Err(error) = put_in {
            log::error!("putting the new version in: {error}");
            return self.start_old(&arguments, REFUSED);
        }
        let sign = self.work.join("sign");
        let end = match self.start(&arguments, SIGN, sign.as_os_str(), true) {
            Ok(mut child) => watch(&mut child, &sign, patience),
            Err(error) => {
                log::error!("starting the new version: {error}");
                End::Crashed
            }
        };
        match end {
            End::Well => {
                if let Err(error) = remove_dir_all(&self.work) {
                    log::warn!("deleting the old version: {error}");
                }
            }
            // The old version stays until the next start.
            End::Unclear => {}
            End::Crashed => match self.go_back(settings) {
                Ok(()) => self.start_old(&arguments, WENT_BACK),
                Err(error) => log::error!("going back to the old version: {error}"),
            },
        }
    }

    fn put_in(&mut self, settings: &Path) -> IoResult<()> {
        keep_settings(settings, &self.work)?;
        // So that the next start doesn't try a version again that didn't run.
        self.plan.enter(Stage::Moving, &self.work)?;
        self.change_places()
    }

    fn go_back(&self, settings: &Path) -> IoResult<()> {
        self.change_places()?;
        put_settings_back(settings, &self.work)
            .unwrap_or_else(|error| log::error!("putting the settings of the old version back: {error}"));
        Ok(())
    }

    // In one step, so there's a whole app in its place at any time.
    fn change_places(&self) -> IoResult<()> {
        let text = |path: &Path| CString::new(path.as_os_str().as_bytes()).map_err(Error::other);
        let (app, other) = (text(&self.app)?, text(&self.work.join(OTHER))?);
        // SAFETY: both paths are texts with an end, and outlive the call.
        let result = unsafe { libc::renamex_np(app.as_ptr(), other.as_ptr(), libc::RENAME_SWAP) };
        if result == 0 { Ok(()) } else { Err(Error::last_os_error()) }
    }

    fn start_old(&self, arguments: &[OsString], variable: &str) {
        empty(&self.work);
        let file = self.work.join("message");
        let text = went_back(&self.plan.version, Why::DidntStart);
        let message = match write(&file, &text) {
            Ok(()) => file.into_os_string(),
            Err(error) => {
                log::error!("saying what happened in a file: {error}");
                text.into()
            }
        };
        let started = self.start(arguments, variable, &message, false);
        if let Err(error) = started {
            log::error!("starting the old version again: {error}");
        }
    }

    // By way of the system, as a click on it would. Started directly, macOS would take it for a part of this program when
    // it comes to permissions.
    fn start(&self, arguments: &[OsString], variable: &str, value: &OsStr, waits: bool) -> IoResult<Child> {
        let mut named = OsString::from(format!("{variable}="));
        named.push(value);
        let mut command = Command::new(OPEN);
        for name in [SIGN, WENT_BACK, REFUSED] {
            command.env_remove(name);
        }
        command.arg("-n");
        if waits {
            // Then `open` ends together with the app.
            command.arg("-W");
        }
        command.arg("--env").arg(named).arg(&self.app).arg("--args").args(arguments);
        command.stdin(Stdio::null()).spawn()
    }
}

// All but the lock. The plan goes first, as it's worth nothing without the app.
fn empty(work: &Path) {
    for name in ["plan.json", "plan.new", "sign", "message", "settings.partial", SETTINGS] {
        ignore_missing(remove_file(work.join(name)), name);
    }
    let image = work.join(IMAGE);
    if image.exists() {
        close(&image);
    }
    ignore_missing(remove_dir_all(work.join(OTHER)), OTHER);
}

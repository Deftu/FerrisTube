use std::sync::Arc;

use ferristube_update::{Destination, Kind};

// How this copy of the app replaces itself.
pub struct SelfUpdate {
    pub kind: Kind,
    // The version of the system, as the list of a release counts it.
    pub system: String,
    pub destination: Arc<dyn Destination>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum InstallStep {
    // The system asks the person itself.
    Asks,
    Failed(Refusal),
}

// After the first two, it can be installed again at once. After all others, what was loaded is gone.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    // The person has left the app in the meantime. Nothing has happened, and it can be installed later.
    NotInFront,
    // The system's question went away without an answer. One may still come, if the system takes long.
    Unanswered,
    // The person said no to the system's question.
    Cancelled,
    // The person, or somebody who looks after the phone, doesn't let the app install anything.
    NotAllowed,
    // The system only takes apps of developers that its maker knows.
    Unverified,
    // This copy is signed by somebody else. The way out is to remove it, and install it from the website.
    OtherKey,
    // The installed one is newer.
    Older,
    NoRoom,
    // Not for this phone.
    Unfit,
    // It isn't what was signed any more, or the system can't read it.
    Damaged,
    // The system doesn't have it any more, as after another refusal, or after some days.
    Gone,
    Other,
}

#[cfg(target_os = "android")]
mod system {
    use std::io::{Error as IoError, Result as IoResult, Write};
    use std::sync::{Arc, Mutex, MutexGuard, Once, PoisonError};
    use std::thread::Builder;

    use anyhow::{Context, Error, Result};
    use ferristube_android_sys::Argument::{Bytes, Int, Long};
    use ferristube_android_sys::{
        Event, Topic, call_static, call_static_bool, call_static_bytes, call_static_ints, call_static_long, listen,
    };
    use ferristube_update::{Destination, Incoming, Kind, Loaded, Package, Problem, ProblemKind};
    use futures::channel::mpsc::{UnboundedReceiver, UnboundedSender, unbounded};
    use futures::channel::oneshot::{Receiver, Sender, channel};

    use super::{InstallStep, Refusal, SelfUpdate};

    const UPDATES: &str = "Updates";

    // The numbers of the event, as in `Updates.java`. All others are Android's own.
    const FORBIDDEN: i64 = 100;
    const ALLOWED: i64 = 101;
    const UNVERIFIED: i64 = 102;
    const UNANSWERED: i64 = 103;

    static STEPS: Mutex<Option<UnboundedSender<InstallStep>>> = Mutex::new(None);
    static ASKED: Mutex<Option<Sender<bool>>> = Mutex::new(None);
    // What Android has been given, and its hash. Nobody can change it any more, and nobody can read it.
    static SEALED: Mutex<Option<(i32, [u8; 32])>> = Mutex::new(None);

    pub fn self_update() -> Option<SelfUpdate> {
        // The only one that there is a package for.
        if !cfg!(target_arch = "aarch64") {
            return None;
        }
        let level = call_static_long(UPDATES, "level", &[]);
        let level = level.inspect_err(|error| log::warn!("Android's version: {error:#}")).ok()?;
        Some(SelfUpdate { kind: Kind::AndroidArm64, system: level.to_string(), destination: Arc::new(Sessions) })
    }

    // Each package goes into a session of Android's installer, which keeps it until it's installed or thrown away.
    struct Sessions;

    struct Session {
        id: i32,
        is_finished: bool,
    }

    impl Destination for Sessions {
        fn find(&self, package: &Package) -> Option<Loaded> {
            let is_right = |id: &i32| is_sealed(*id, package) || hash(*id).is_some_and(|hash| hash == package.sha256);
            sessions().into_iter().find(is_right).map(Loaded::Session)
        }

        fn begin(&self, package: &Package) -> Result<Box<dyn Incoming>, Problem> {
            self.clear();
            let size = i64::try_from(package.size).map_err(|error| problem(&error.into()))?;
            match call_static_long(UPDATES, "begin", &[Long(size)]).map_err(|error| problem(&error))? {
                missing @ ..0 => {
                    let missing = missing.unsigned_abs();
                    let kind = ProblemKind::NoRoom { missing: Some(missing) };
                    Err(Problem::new(kind, format!("{missing} bytes are missing")))
                }
                id => {
                    let id = i32::try_from(id).map_err(|error| problem(&error.into()))?;
                    Ok(Box::new(Session { id, is_finished: false }))
                }
            }
        }

        fn clear(&self) {
            sessions().into_iter().for_each(abandon);
        }
    }

    impl Write for Session {
        fn write(&mut self, bytes: &[u8]) -> IoResult<usize> {
            let written = call_static(UPDATES, "write", &[Int(self.id), Bytes(bytes)]);
            written.map(|()| bytes.len()).map_err(|error| IoError::other(format!("{error:#}")))
        }

        fn flush(&mut self) -> IoResult<()> {
            Ok(())
        }
    }

    impl Incoming for Session {
        fn finish(mut self: Box<Self>) -> Result<Loaded, Problem> {
            call_static(UPDATES, "finish", &[Int(self.id)]).map_err(|error| problem(&error))?;
            self.is_finished = true;
            Ok(Loaded::Session(self.id))
        }
    }

    impl Drop for Session {
        fn drop(&mut self) {
            if !self.is_finished {
                abandon(self.id);
            }
        }
    }

    fn problem(error: &Error) -> Problem {
        Problem::new(ProblemKind::Disk, format!("{error:#}"))
    }

    fn sessions() -> Vec<i32> {
        call_static_ints(UPDATES, "sessions").unwrap_or_else(|error| {
            log::warn!("the sessions of Android's installer: {error:#}");
            Vec::new()
        })
    }

    fn abandon(id: i32) {
        if let Err(error) = call_static(UPDATES, "abandon", &[Int(id)]) {
            log::warn!("throwing an update away: {error:#}");
        }
    }

    // Reads all of it. Nothing if Android doesn't have it, or not for us.
    fn hash(id: i32) -> Option<Vec<u8>> {
        call_static_bytes(UPDATES, "hash", &[Int(id)]).unwrap_or_else(|error| {
            log::warn!("reading an update: {error:#}");
            None
        })
    }

    fn is_sealed(id: i32, package: &Package) -> bool {
        *lock(&SEALED) == Some((id, package.sha256))
    }

    // Android closes the app if it works, and never opens it again. So only failures are heard of.
    pub fn install_update(package: &Package, session: i32) -> UnboundedReceiver<InstallStep> {
        listen_once();
        let (sender, steps) = unbounded();
        *lock(&STEPS) = Some(sender);
        let package = package.clone();
        let work = move || {
            let refusal = match commit(&package, session) {
                Ok(None) => return,
                Ok(Some(refusal)) => refusal,
                Err(error) => {
                    log::warn!("installing an update: {error:#}");
                    Refusal::Other
                }
            };
            tell(InstallStep::Failed(refusal));
        };
        if let Err(error) = Builder::new().name("update".to_owned()).spawn(work) {
            log::warn!("installing an update: {error}");
            tell(InstallStep::Failed(Refusal::Other));
        }
        steps
    }

    fn commit(package: &Package, session: i32) -> Result<Option<Refusal>> {
        if !sessions().contains(&session) {
            return Ok(Some(Refusal::Gone));
        }
        // Days can lie between the download and this.
        if !is_sealed(session, package) {
            let Some(hash) = hash(session) else {
                abandon(session);
                return Ok(Some(Refusal::Gone));
            };
            if hash != package.sha256 {
                abandon(session);
                return Ok(Some(Refusal::Damaged));
            }
        }
        if !call_static_bool(UPDATES, "commit", &[Int(session)]).context("asking Android")? {
            return Ok(Some(Refusal::NotInFront));
        }
        *lock(&SEALED) = Some((session, package.sha256));
        Ok(None)
    }

    // Whether the person lets the app install something. Without it, Android asks for that in the middle of an update.
    pub fn may_install_updates() -> bool {
        call_static_bool(UPDATES, "mayInstall", &[]).unwrap_or_else(|error| {
            log::warn!("whether updates are allowed: {error:#}");
            false
        })
    }

    // Opens the page of Android's settings for that. The answer comes once the person is back.
    pub fn ask_to_install_updates() -> Receiver<bool> {
        listen_once();
        let (sender, answer) = channel();
        *lock(&ASKED) = Some(sender);
        if let Err(error) = call_static(UPDATES, "askToInstall", &[]) {
            log::warn!("the page to allow updates on: {error:#}");
            answer_asked(false);
        }
        answer
    }

    fn listen_once() {
        static LISTENS: Once = Once::new();
        LISTENS.call_once(|| {
            listen(Topic::Updates, on_event);
            if let Err(error) = call_static(UPDATES, "listen", &[]) {
                log::warn!("listening to Android's installer: {error:#}");
            }
        });
    }

    fn on_event(event: Event) {
        match event.number {
            ALLOWED => answer_asked(true),
            FORBIDDEN => answer_asked(false),
            number => tell(step(number, &event.text)),
        }
    }

    fn answer_asked(is_allowed: bool) {
        if let Some(asked) = lock(&ASKED).take() {
            let _ = asked.send(is_allowed);
        }
    }

    fn tell(step: InstallStep) {
        if let Some(steps) = &*lock(&STEPS) {
            let _ = steps.unbounded_send(step);
        }
    }

    // Android's statuses say too little, and its words begin with the exact reason.
    fn step(status: i64, text: &str) -> InstallStep {
        let refusal = match status {
            -1 => return InstallStep::Asks,
            UNVERIFIED => Refusal::Unverified,
            UNANSWERED => Refusal::Unanswered,
            _ if text.contains("VERSION_DOWNGRADE") => Refusal::Older,
            _ if text.contains("UPDATE_INCOMPATIBLE") => Refusal::OtherKey,
            _ if text.contains("USER_RESTRICTED") => Refusal::NotAllowed,
            2 => Refusal::NotAllowed,
            3 => Refusal::Cancelled,
            4 => Refusal::Damaged,
            6 => Refusal::NoRoom,
            7 => Refusal::Unfit,
            _ => Refusal::Other,
        };
        InstallStep::Failed(refusal)
    }

    fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
        mutex.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

#[cfg(not(target_os = "android"))]
mod system {
    use ferristube_update::Package;
    use futures::channel::mpsc::{UnboundedReceiver, unbounded};
    use futures::channel::oneshot::{Receiver, channel};

    use super::{InstallStep, Refusal, SelfUpdate};

    // An iPhone lets no app do that.
    pub fn self_update() -> Option<SelfUpdate> {
        None
    }

    pub fn install_update(_: &Package, _: i32) -> UnboundedReceiver<InstallStep> {
        let (sender, steps) = unbounded();
        let _ = sender.unbounded_send(InstallStep::Failed(Refusal::Other));
        steps
    }

    pub fn may_install_updates() -> bool {
        false
    }

    pub fn ask_to_install_updates() -> Receiver<bool> {
        let (sender, answer) = channel();
        let _ = sender.send(false);
        answer
    }
}

pub use system::{ask_to_install_updates, install_update, may_install_updates, self_update};

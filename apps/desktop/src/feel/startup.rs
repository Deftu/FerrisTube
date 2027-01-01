use std::env::current_exe;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use anyhow::Result;
use ferristube_links_sys::Registry;
use gpui::{App, Task};

// The system starts the program with it. No link looks like this, so a program that runs already ignores it.
pub const START_FLAG: &str = "--in-background";

// Whether the system starts the app when the user signs in.
pub struct Startup {
    registry: Registry,
    job: Arc<Job>,
}

struct Job {
    is_wanted: AtomicBool,
    // Only one at a time, or an older wish could win.
    turn: Mutex<()>,
}

impl Startup {
    pub fn new(registry: Registry) -> Self {
        Self { registry, job: Arc::new(Job { is_wanted: AtomicBool::new(false), turn: Mutex::default() }) }
    }

    // `is_new` is for somebody who has just switched it on.
    pub fn set(&self, is_wanted: bool, is_new: bool, cx: &App) {
        self.job.is_wanted.store(is_wanted, Ordering::Relaxed);
        let (registry, job) = (self.registry, self.job.clone());
        cx.background_executor()
            .spawn(async move {
                let _turn = job.turn.lock().unwrap_or_else(PoisonError::into_inner);
                let settle = || -> Result<()> {
                    let program = current_exe()?;
                    if !job.is_wanted.load(Ordering::Relaxed) {
                        return registry.stop_starting(&program, START_FLAG);
                    }
                    if is_new {
                        registry.allow_start()?;
                    }
                    registry.start_at_sign_in(&program, START_FLAG)
                };
                if let Err(error) = settle() {
                    log::error!("starting with the computer wasn't changed: {error:#}");
                }
            })
            .detach();
    }

    // Whether the user has switched it off in the system itself.
    pub fn is_blocked(&self, cx: &App) -> Task<bool> {
        let registry = self.registry;
        cx.background_executor().spawn(async move { registry.is_start_blocked() })
    }
}

// For the uninstaller.
pub fn forget_start(registry: Registry) {
    let forgotten = current_exe().map_err(Into::into).and_then(|program| registry.stop_starting(&program, START_FLAG));
    if let Err(error) = forgotten {
        log::error!("the app still starts with the computer: {error:#}");
    }
}

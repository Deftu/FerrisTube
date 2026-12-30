use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{LazyLock, OnceLock};
use std::thread::{Builder, Thread, park, sleep};
use std::time::{Duration, Instant};

use anyhow::{Context, Result};
use gpui::Window;
use zbus::blocking::Connection;

const SERVICE: &str = "org.freedesktop.ScreenSaver";
const PATH: &str = "/org/freedesktop/ScreenSaver";
const INTERVAL: Duration = Duration::from_secs(5);
// In seconds without a new picture, before the screen may turn off again.
const PATIENCE: u64 = 15;

static START: LazyLock<Instant> = LazyLock::new(Instant::now);
// In seconds since the start.
static LAST_PICTURE: AtomicU64 = AtomicU64::new(0);
static RESTS: AtomicBool = AtomicBool::new(false);
static KEEPER: OnceLock<Option<Thread>> = OnceLock::new();

// The window asks for it with every new picture of a video, so the screen stays on as long as these come.
pub fn request_present(window: &Window) {
    window.request_present();
    LAST_PICTURE.store(START.elapsed().as_secs(), Ordering::SeqCst);
    let keeper = KEEPER.get_or_init(|| {
        let started = Builder::new().name("awake".into()).spawn(run);
        started
            .inspect_err(|error| log::warn!("the screen can turn off during videos: {error}"))
            .ok()
            .map(|keeper| keeper.thread().clone())
    });
    if RESTS.load(Ordering::SeqCst)
        && let Some(keeper) = keeper
    {
        keeper.unpark();
    }
}

fn shows_video() -> bool {
    START.elapsed().as_secs().saturating_sub(LAST_PICTURE.load(Ordering::SeqCst)) < PATIENCE
}

fn run() {
    loop {
        // The desktop also lets go of it when the connection ends.
        let lock = Lock::take().inspect_err(|error| log::info!("the screen can turn off: {error:#}")).ok();
        while shows_video() {
            sleep(INTERVAL);
        }
        drop(lock);
        RESTS.store(true, Ordering::SeqCst);
        // Looks again after saying so, because a picture that came before that would wake nobody.
        while !shows_video() {
            park();
        }
        RESTS.store(false, Ordering::SeqCst);
    }
}

struct Lock {
    connection: Connection,
    cookie: u32,
}

impl Lock {
    fn take() -> Result<Self> {
        let connection = Connection::session().context("reaching the desktop")?;
        let request = ("FerrisTube", "A video is playing");
        let reply = connection
            .call_method(Some(SERVICE), PATH, Some(SERVICE), "Inhibit", &request)
            .context("asking to keep the screen on")?;
        let cookie = reply.body().deserialize()?;
        Ok(Self { connection, cookie })
    }
}

impl Drop for Lock {
    fn drop(&mut self) {
        let answer = self.connection.call_method(Some(SERVICE), PATH, Some(SERVICE), "UnInhibit", &self.cookie);
        if let Err(error) = answer {
            log::info!("letting the screen turn off: {error}");
        }
    }
}

mod dialog;
mod farewell;
mod forget;
mod words;

use std::env::current_exe;
use std::io;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context as _, Result};
use ferristube_data_sys::{HELPERS_END_WITH_APP, Part, Places, Videos, What, find};
use gpui::prelude::*;
use gpui::{App, Context, Entity, FocusHandle, Global, Task, Window};
use parking_lot::Mutex;

use self::forget::other_copy_runs;
pub use self::forget::{Forget, helper, request};
use crate::motion::Presence;

const LOOK_AGAIN: Duration = Duration::from_secs(1);

// Waits for the end of the app. Only then nothing of it writes any more, or has a file open.
static HELPER: Mutex<Option<Child>> = Mutex::new(None);

#[derive(Clone)]
pub struct Setup {
    pub places: Places,
    // Whether another copy of the app runs, which would write some of it again.
    pub others_run: Arc<dyn Fn() -> bool + Send + Sync>,
    pub helper: fn(What) -> io::Result<Command>,
}

pub fn usual_setup() -> Result<Setup> {
    let places = Places::of(&current_exe()?)?;
    let own = places.clone();
    Ok(Setup { places, others_run: Arc::new(move || other_copy_runs(&own)), helper })
}

// Asks whether to delete all that the app has saved, and sees to it.
pub struct YourData {
    setup: Setup,
    is_open: bool,
    presence: Presence,
    known: Option<Known>,
    others_run: bool,
    has_videos: bool,
    problem: Option<&'static str>,
    look: Option<Task<()>>,
    cancel: FocusHandle,
    tick: FocusHandle,
    confirm: FocusHandle,
    // What had the focus before.
    back: Option<FocusHandle>,
}

struct Known {
    settings: u64,
    rest: u64,
    videos: Vec<Videos>,
}

struct Shared(Entity<YourData>);

impl Global for Shared {}

impl YourData {
    pub fn start(setup: Setup, cx: &mut App) {
        let data = cx.new(|cx| Self {
            setup,
            is_open: false,
            presence: Presence::hidden(),
            known: None,
            others_run: false,
            has_videos: false,
            problem: None,
            look: None,
            cancel: cx.focus_handle(),
            tick: cx.focus_handle(),
            confirm: cx.focus_handle(),
            back: None,
        });
        cx.set_global(Shared(data));
    }

    pub fn of(cx: &App) -> Entity<Self> {
        cx.global::<Shared>().0.clone()
    }

    pub fn is_open(&self) -> bool {
        self.is_open
    }

    pub fn ask(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        (self.known, self.problem) = (None, None);
        (self.others_run, self.has_videos, self.is_open) = (false, false, true);
        self.back = window.focused(cx);
        self.presence.set(true);
        window.focus(&self.cancel, cx);
        self.look(cx);
        cx.notify();
    }

    fn look(&mut self, cx: &mut Context<Self>) {
        let Setup { places, others_run, .. } = self.setup.clone();
        self.look = Some(cx.spawn(async move |this, cx| {
            let known = cx.background_spawn(async move { Known::read(&places) }).await;
            let _ = this.update(cx, |this, cx| {
                this.known = Some(known);
                cx.notify();
            });
            loop {
                let others_run = others_run.clone();
                let others_run = cx.background_spawn(async move { others_run() }).await;
                let told = this.update(cx, |this, cx| {
                    if this.others_run != others_run {
                        this.others_run = others_run;
                        cx.notify();
                    }
                });
                if told.is_err() {
                    return;
                }
                cx.background_executor().timer(LOOK_AGAIN).await;
            }
        }));
    }

    fn close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.is_open = false;
        self.look = None;
        self.presence.set(false);
        if let Some(back) = self.back.take() {
            window.focus(&back, cx);
        }
        cx.notify();
    }

    fn can_delete(&self) -> bool {
        self.is_open && self.known.is_some() && !self.others_run
    }

    fn delete(&mut self, cx: &mut Context<Self>) {
        if !self.can_delete() {
            return;
        }
        let what = What { settings: true, videos: self.has_videos, rest: true };
        match self.start_helper(what) {
            Ok(()) => cx.quit(),
            Err(error) => {
                log::error!("nothing was deleted: {error:#}");
                self.problem = Some(words::NOT_STARTED);
                cx.notify();
            }
        }
    }

    fn start_helper(&self, what: What) -> Result<()> {
        let mut helper = (self.setup.helper)(what).context("finding the program")?;
        let helper = helper.stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::null()).spawn();
        *HELPER.lock() = Some(helper.context("starting the one that deletes")?);
        Ok(())
    }
}

impl Known {
    fn read(places: &Places) -> Self {
        let found = find(places);
        let bytes = |part: Option<Part>| part.map_or(0, |part| part.bytes);
        Self { settings: bytes(found.settings), rest: bytes(found.rest), videos: found.videos }
    }

    // Those that can be deleted now: how many, their size, and where they are.
    fn here(&self) -> Option<(u32, u64, Vec<&PathBuf>)> {
        let here: Vec<_> = self.videos.iter().filter(|videos| videos.stays.is_none()).collect();
        let (count, bytes) = here.iter().fold((0, 0), |(count, bytes), it| (count + it.count, bytes + it.bytes));
        (!here.is_empty()).then(|| (count, bytes, here.iter().map(|videos| &videos.folder).collect()))
    }
}

// For when everything is written. Nothing is deleted before.
pub fn let_go() {
    let Some(mut helper) = HELPER.lock().take() else { return };
    // Its files go too.
    ferristube_log::close();
    drop(helper.stdin.take());
    if HELPERS_END_WITH_APP {
        let _ = helper.wait();
    }
}

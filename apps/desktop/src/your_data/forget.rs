use std::env::current_exe;
use std::ffi::OsString;
use std::io::{self, copy, sink, stdin};
use std::process::Command;
use std::thread::{sleep, spawn};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail};
use ferristube_data_sys::{HELPERS_END_WITH_APP, Left, Places, What, find};
use ferristube_links_sys::{Registry, Start, claim, others_run};
use ferristube_notifications_sys::Center;
use futures::channel::mpsc::{UnboundedSender, unbounded};
use gpui::SharedString;

use super::farewell::{self, News};
use super::words;
use crate::browser::forget_links;
use crate::feel::forget_start;
use crate::settings::{Folders, Settings};

const FLAG: &str = "--forget-data";
const SETTINGS: &str = "settings";
const VIDEOS: &str = "videos";
// Started by the app itself, which ends now. There's somebody to tell what stayed.
const AFTER_APP: &str = "after-app";

const ALL_GONE: i32 = 0;
const SOME_LEFT: i32 = 1;
const NOT_UNDERSTOOD: i32 = 2;
const IN_USE: i32 = 3;

// The app that has just ended can take a moment to be gone.
const PATIENCE: Duration = Duration::from_secs(10);
const RETRY: Duration = Duration::from_millis(100);

pub struct Request {
    what: What,
    is_after_app: bool,
}

#[derive(Clone)]
pub enum Outcome {
    // Everything that stayed, which is nothing if all went well.
    Done(Vec<Left>),
    InUse,
}

// What it works on. Trying it out needs another one than the real one.
pub struct Forget {
    pub places: Places,
    pub registry: Registry,
    pub others_run: fn(&Places) -> bool,
}

// Nothing if the program was started for something else.
pub fn request(args: impl IntoIterator<Item = OsString>) -> Option<Result<Request>> {
    let mut args = args.into_iter().skip(1);
    (args.next()? == FLAG).then(|| {
        let mut request = Request { what: What::NOTHING, is_after_app: false };
        for word in args {
            match word.to_str() {
                Some(SETTINGS) => request.what.settings = true,
                Some(VIDEOS) => request.what.videos = true,
                Some(AFTER_APP) => request.is_after_app = true,
                _ => bail!("{FLAG} takes {SETTINGS}, {VIDEOS} or both"),
            }
        }
        if request.what == What::NOTHING {
            bail!("{FLAG} needs {SETTINGS}, {VIDEOS} or both");
        }
        request.what.rest = true;
        Ok(request)
    })
}

// What the app starts to have everything deleted after its own end.
pub fn helper(what: What) -> io::Result<Command> {
    let mut helper = Command::new(current_exe()?);
    helper.arg(FLAG).args(what.settings.then_some(SETTINGS)).args(what.videos.then_some(VIDEOS)).arg(AFTER_APP);
    Ok(helper)
}

impl Forget {
    pub fn of_this_program() -> Result<Self> {
        Ok(Self { places: Places::of(&current_exe()?)?, registry: Registry::SYSTEM, others_run: other_copy_runs })
    }

    // Blocks, and returns the code for the program's end.
    pub fn run(self, request: Result<Request>) -> i32 {
        let Request { what, is_after_app } = match request {
            Ok(request) => request,
            Err(error) => {
                eprintln!("{error:#}");
                return NOT_UNDERSTOOD;
            }
        };
        if !is_after_app {
            let outcome = self.delete(what, false, &unbounded().0);
            tell(&outcome).iter().for_each(|line| println!("{line}"));
            return code(&outcome);
        }
        // It ends when the app is gone, or has let go.
        let _ = copy(&mut stdin(), &mut sink());
        let appearance = Settings::load(&Folders::from(&self.places)).appearance;
        let (sender, news) = unbounded();
        let deleting = spawn(move || {
            let outcome = self.delete(what, true, &sender);
            let _ = sender.unbounded_send(News::Done(outcome.clone()));
            outcome
        });
        farewell::show(news, appearance);
        deleting.join().map_or(SOME_LEFT, |outcome| code(&outcome))
    }

    fn delete(&self, what: What, is_after_app: bool, news: &UnboundedSender<News>) -> Outcome {
        let settings = self.places.settings();
        // The app that waits for the end of this still has the place.
        let is_held = is_after_app && HELPERS_END_WITH_APP;
        let start = Instant::now();
        // As long as it's claimed, opening the app again does nothing.
        let _claimed = loop {
            match (!is_held).then(|| claim(&settings, "")) {
                Some(Ok(Start::PassedOn)) if is_after_app && start.elapsed() < PATIENCE => sleep(RETRY),
                Some(Ok(Start::PassedOn)) => return Outcome::InUse,
                Some(Ok(first @ Start::First(..))) => break Some(first),
                Some(Err(error)) => {
                    log::warn!("the app can be opened meanwhile: {error:#}");
                    break None;
                }
                None => break None,
            }
        };
        if (self.others_run)(&self.places) {
            return Outcome::InUse;
        }
        let found = find(&self.places);
        if what.settings {
            let saved = Settings::load(&Folders::from(&self.places));
            forget_links(self.registry, &saved.links);
            forget_start(self.registry);
            let (center, _clicks) = Center::start();
            center.unregister();
            center.close();
        }
        Outcome::Done(found.delete(what, &mut |part| {
            let _ = news.unbounded_send(News::Progress(part));
        }))
    }
}

// Another copy would save its devices and TVs again, which both share.
pub fn other_copy_runs(places: &Places) -> bool {
    others_run(&places.settings()).context("looking for other copies").unwrap_or_else(|error| {
        log::warn!("{error:#}");
        false
    })
}

fn code(outcome: &Outcome) -> i32 {
    match outcome {
        Outcome::Done(left) if left.is_empty() => ALL_GONE,
        Outcome::Done(_) => SOME_LEFT,
        Outcome::InUse => IN_USE,
    }
}

pub fn tell(outcome: &Outcome) -> Vec<SharedString> {
    match outcome {
        Outcome::Done(left) => left.iter().map(words::left).collect(),
        Outcome::InUse => vec![words::OTHERS.into()],
    }
}

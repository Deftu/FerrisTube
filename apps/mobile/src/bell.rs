use std::time::{Duration, SystemTime};

use ferristube_backend::{Backend, unless_offline};
use ferristube_innertube::EditFailure;
use ferristube_text as text;
use gpui::{App, Context, Global, SharedString, Task};
use log::Level;

// YouTube is never asked for the number more often than this.
const PAUSE: Duration = Duration::from_secs(5 * 60);
const MOST: u32 = 9;

// What the bell shows, if there is something new.
#[derive(Default)]
pub struct Unseen(pub Option<SharedString>);

impl Global for Unseen {}

// Counts the notifications that the person hasn't seen.
pub struct Bell {
    backend: Backend,
    // By the clock on the wall, as timers stand still while a phone sleeps.
    asked: Option<SystemTime>,
    load: Option<Task<()>>,
}

impl Bell {
    pub fn new(cx: &mut Context<Self>) -> Self {
        let mut this = Self { backend: cx.global::<Backend>().clone(), asked: None, load: None };
        this.ask(cx);
        this
    }

    // For somebody else.
    pub fn start_over(&mut self, cx: &mut Context<Self>) {
        self.asked = None;
        self.load = None;
        show(0, cx);
        self.ask(cx);
    }

    // Unless that was just now.
    pub fn ask(&mut self, cx: &mut Context<Self>) {
        let Some(who) = self.backend.youtube.account().identity() else { return };
        let was_just_now = self.asked.is_some_and(|asked| asked.elapsed().is_ok_and(|age| age < PAUSE));
        if was_just_now {
            return;
        }
        self.asked = Some(SystemTime::now());
        let youtube = self.backend.youtube.clone();
        let count = self.backend.run(async move { youtube.unseen_notifications(&who).await });
        self.load = Some(cx.spawn(async move |_, cx| match count.await {
            Ok(count) => cx.update(|cx| show(count, cx)),
            Err(error) => {
                log::log!(unless_offline(&error, Level::Warn), "the number of notifications didn't load: {error:#}")
            }
        }));
    }

    // Loading the list makes them seen.
    pub fn see(&mut self, cx: &mut Context<Self>) {
        self.asked = Some(SystemTime::now());
        self.load = None;
        show(0, cx);
    }
}

fn show(count: u32, cx: &mut App) {
    let text = match count {
        0 => None,
        1..=MOST => Some(count.to_string().into()),
        _ => Some(format!("{MOST}+").into()),
    };
    if cx.global::<Unseen>().0 != text {
        cx.set_global(Unseen(text));
    }
}

pub fn failed(failure: &EditFailure) -> SharedString {
    match failure {
        EditFailure::Refused(_) => text::phone::NOT_SAVED.get().into(),
        EditFailure::Unclear(_) => text::phone::NO_ANSWER.get().into(),
    }
}

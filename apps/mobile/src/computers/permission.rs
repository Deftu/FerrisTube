use std::rc::Rc;

use ferristube_links_sys::Registry;
use ferristube_nearby_sys::refusals;
use ferristube_ui::icons::Icon;
use futures::StreamExt;
use gpui::{App, Context, Task, Window};

use super::Computers;
use crate::notice::Notice;
use crate::sheet::Entry;

pub const NEEDS_NETWORK: &str = "To find your other devices, turn on \"Local Network\" for FerrisTube.";
pub const OPEN_SETTINGS: &str = "Open Settings";

// Some phones ask the person whether an app may look for devices around it.
pub struct Permission {
    is_refused: bool,
    _answers: Task<()>,
}

impl Permission {
    pub fn new(cx: &Context<Computers>) -> Self {
        let mut answers = refusals();
        let answers = cx.spawn(async move |this, cx| {
            while let Some(is_refused) = answers.next().await {
                let known = this.update(cx, |this, cx| {
                    this.permission.is_refused = is_refused;
                    cx.notify();
                });
                if known.is_err() {
                    return;
                }
            }
        });
        Self { is_refused: false, _answers: answers }
    }
}

impl Computers {
    pub fn is_refused(&self) -> bool {
        self.permission.is_refused
    }
}

pub fn open_settings(cx: &mut App) {
    if let Err(error) = Registry::SYSTEM.open_settings(None) {
        log::warn!("the phone's settings: {error:#}");
        Notice::tell("Couldn't open Settings", cx);
    }
}

pub fn settings_entry() -> Entry {
    Entry::new(Icon::Settings, OPEN_SETTINGS, Rc::new(|_: &mut Window, cx: &mut App| open_settings(cx)))
}

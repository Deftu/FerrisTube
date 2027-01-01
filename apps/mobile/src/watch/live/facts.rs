use std::time::Duration;

use ferristube_backend::unless_offline;
use ferristube_innertube::{ChatOffer, LiveFacts};
use gpui::{App, Context, SharedString, Task};
use log::Level;

use super::super::{PanelKind, Watch, WatchEvent};
use super::LiveChatEvent;
use crate::destination::Destination;

const FIRST_WAIT: Duration = Duration::from_secs(5);
const WAIT_AFTER_ERROR: Duration = Duration::from_secs(60);

// Keeps "1,234 watching now" up to date while somebody sees the page of a live video.
#[derive(Default)]
pub struct LiveClock {
    // Whether the page shows, and whether its video is live.
    is_seen: bool,
    is_live: bool,
    // Whether the chat shows beside a video that fills the screen.
    is_chat_beside: bool,
    // YouTube has nothing more to tell.
    is_over: bool,
    task: Option<Task<()>>,
}

impl Watch {
    // The player knows whether the page can be seen.
    pub fn set_seen(&mut self, is_seen: bool, is_live: bool, is_chat_beside: bool, cx: &mut Context<Self>) {
        (self.live.is_seen, self.live.is_live, self.live.is_chat_beside) = (is_seen, is_live, is_chat_beside);
        self.follow_live(cx);
    }

    // For another video.
    pub(in crate::watch) fn forget_live(&mut self, id: SharedString, cx: &mut Context<Self>) {
        self.live.task = None;
        self.live.is_over = false;
        self.chat.update(cx, |chat, cx| chat.open(id, None, None, cx));
    }

    // Once the page is there.
    pub(in crate::watch) fn open_chat(&mut self, offer: Option<ChatOffer>, cx: &mut Context<Self>) {
        let Some(id) = self.video.as_ref().map(|video| video.id.clone()) else { return };
        let channel = self.channel().map(|(id, _)| id.to_owned());
        self.chat.update(cx, |chat, cx| chat.open(id, channel, offer, cx));
        self.list.remeasure_items(0..1);
        self.follow_live(cx);
    }

    pub(in crate::watch) fn on_chat(&mut self, event: &LiveChatEvent, cx: &mut Context<Self>) {
        let event = match event {
            LiveChatEvent::Follow(target) => return self.follow(target, cx),
            LiveChatEvent::Outside(address) => WatchEvent::Go(Destination::Outside(address.clone())),
            LiveChatEvent::Say(text) => WatchEvent::Say(text.clone()),
            LiveChatEvent::Needs(deed) => WatchEvent::Needs(*deed),
            LiveChatEvent::Menu(menu) => WatchEvent::Menu(menu.clone()),
            LiveChatEvent::Write(writing) => WatchEvent::Write(writing.clone()),
        };
        cx.emit(event);
    }

    pub fn wants_moment(&self, cx: &App) -> bool {
        self.chat.read(cx).wants_moment()
    }

    pub fn show_moment(&self, position: f64, cx: &mut Context<Self>) {
        self.chat.update(cx, |chat, _| chat.show_moment(position));
    }

    fn is_chat_seen(&self) -> bool {
        self.live.is_chat_beside || self.live.is_seen && self.has_panel() && self.panel.kind == PanelKind::Chat
    }

    // Belongs in every render, as a finger closes the panel without a word.
    pub(in crate::watch) fn follow_panel(&self, cx: &mut Context<Self>) {
        if self.chat.read(cx).is_seen() != self.is_chat_seen() {
            // Nobody would hear of a change while the page is drawn.
            let this = cx.weak_entity();
            cx.defer(move |cx| {
                let _ = this.update(cx, Self::follow_live);
            });
        }
    }

    pub(in crate::watch) fn follow_live(&mut self, cx: &mut Context<Self>) {
        let is_chat_seen = self.is_chat_seen();
        self.chat.update(cx, |chat, cx| chat.set_seen(is_chat_seen, cx));
        let is_wanted = self.live.is_seen && self.live.is_live && !self.live.is_over && self.details.is_some();
        if !is_wanted {
            self.live.task = None;
        } else if self.live.task.is_none() {
            self.live.task = Some(self.ask_for_facts(cx));
        }
    }

    fn ask_for_facts(&self, cx: &Context<Self>) -> Task<()> {
        let (backend, id) = (self.backend.clone(), self.video.as_ref().map(|video| video.id.clone()));
        cx.spawn(async move |this, cx| {
            let Some(id) = id else { return };
            let (mut wait, mut next) = (FIRST_WAIT, None::<String>);
            loop {
                cx.background_executor().timer(wait).await;
                let (youtube, id, token) = (backend.youtube.clone(), id.clone(), next.take());
                let facts = match backend.run(async move { youtube.live_facts(&id, token.as_deref()).await }).await {
                    Ok(facts) => facts,
                    Err(error) => {
                        log::log!(
                            unless_offline(&error, Level::Warn),
                            "the numbers of a live stream didn't load: {error:#}"
                        );
                        wait = WAIT_AFTER_ERROR;
                        continue;
                    }
                };
                (wait, next) = (facts.wait, facts.next.clone());
                let is_over = next.is_none();
                if this.update(cx, |this, cx| this.show_facts(facts, is_over, cx)).is_err() || is_over {
                    return;
                }
            }
        })
    }

    fn show_facts(&mut self, facts: LiveFacts, is_over: bool, cx: &mut Context<Self>) {
        self.live.is_over = is_over;
        let Some(details) = &mut self.details else { return };
        let [views, date] = &mut details.facts;
        let mut has_changed = false;
        for (old, new) in [(views, facts.views), (date, facts.date)] {
            if let Some(new) = new.filter(|new| old.as_ref().is_none_or(|old| **old != **new)) {
                *old = Some(new.into());
                has_changed = true;
            }
        }
        if let Some(title) = facts.title.filter(|title| *details.title != **title) {
            details.title = title.into();
            has_changed = true;
        }
        if has_changed {
            cx.notify();
        }
    }
}

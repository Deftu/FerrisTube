use std::time::Duration;

use gpui::{Context, Task, Window};
use log::Level;

use crate::backend::unless_offline;

use super::WatchPage;
use super::on_screen::OnScreen;

const FIRST_WAIT: Duration = Duration::from_secs(5);
const WAIT_AFTER_ERROR: Duration = Duration::from_secs(60);

// Keeps "1,234 watching now" up to date while the page of a live video is open.
#[derive(Default)]
pub struct LiveFactsClock {
    on_screen: OnScreen,
    task: Option<Task<()>>,
    // False from a change until it's drawn, which never happens in a window that's hidden.
    is_seen: bool,
    is_over: bool,
}

impl LiveFactsClock {
    pub fn reset(&mut self) {
        self.task = None;
        self.is_over = false;
    }
}

impl WatchPage {
    // To call in every render.
    pub(super) fn follow_live_facts(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.live_facts.is_seen = true;
        let is_live = self.details.is_some() && self.player.read(cx).is_live();
        if !is_live || self.live_facts.is_over {
            self.live_facts.task = None;
            return;
        }
        let mut on_screen = std::mem::take(&mut self.live_facts.on_screen);
        on_screen.mark(window, cx, |this| &mut this.live_facts.on_screen, |this, _| this.live_facts.task = None);
        self.live_facts.on_screen = on_screen;
        if self.live_facts.task.is_none() {
            self.live_facts.task = Some(self.ask_for_live_facts(cx));
        }
    }

    fn ask_for_live_facts(&self, cx: &Context<Self>) -> Task<()> {
        let (backend, video_id) = (self.backend.clone(), self.video_id.clone());
        cx.spawn(async move |this, cx| {
            let (mut wait, mut next) = (FIRST_WAIT, None::<String>);
            loop {
                cx.background_executor().timer(wait).await;
                let is_seen = this.update(cx, |this, _| {
                    if !this.live_facts.is_seen {
                        this.live_facts.task = None;
                    }
                    this.live_facts.is_seen
                });
                if !is_seen.unwrap_or(false) {
                    return;
                }
                let (youtube, id, token) = (backend.youtube.clone(), video_id.clone(), next.take());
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
                let shown = this.update(cx, |this, cx| {
                    if this.details.as_mut().is_some_and(|details| details.set_live(facts)) {
                        this.live_facts.is_seen = false;
                        cx.notify();
                    }
                    this.live_facts.is_over = is_over;
                });
                if shown.is_err() || is_over {
                    return;
                }
            }
        })
    }
}

use std::rc::Rc;
use std::time::Duration;

use ferristube_ui::icons::Icon;
use ferristube_ui::motion::Presence;
use ferristube_ui::theme::{Theme, black};
use gpui::prelude::*;
use gpui::{App, Context, Pixels, Role, SharedString, Window, div, px};

use crate::touch::{Finger, Pull};

const OPEN: Duration = Duration::from_millis(250);
const CLOSE: Duration = Duration::from_millis(200);
const ENTRY: f32 = 48.0;
const HANDLE: f32 = 24.0;
const MARGIN: f32 = 8.0;
// Pulled down this far, or thrown this fast in pixels per second, it goes away.
const LET_GO: f32 = 60.0;
const THROW: f32 = 600.0;

type Act = Rc<dyn Fn(&mut Window, &mut App)>;

pub struct Entry {
    pub icon: Icon,
    pub name: SharedString,
    pub act: Act,
}

// Comes up from below, over everything else.
pub struct Sheet {
    entries: Vec<Entry>,
    presence: Presence,
    finger: Finger,
    pulled: Pixels,
}

impl Sheet {
    pub fn new() -> Self {
        Self {
            entries: Vec::new(),
            presence: Presence::hidden().lasting(OPEN, CLOSE),
            finger: Finger::default(),
            pulled: px(0.0),
        }
    }

    pub fn open(&mut self, entries: Vec<Entry>, cx: &mut Context<Self>) {
        self.entries = entries;
        self.pulled = px(0.0);
        self.presence.set(true);
        cx.notify();
    }

    pub fn close(&mut self, cx: &mut Context<Self>) {
        self.presence.set(false);
        cx.notify();
    }

    pub fn is_open(&self) -> bool {
        self.presence.is_shown()
    }

    // Follows the back gesture, from 0 to 1.
    pub fn lean(&mut self, share: f32, cx: &mut Context<Self>) {
        self.pulled = px(LET_GO * share);
        cx.notify();
    }

    fn on_pull(&mut self, pull: Pull, cx: &mut Context<Self>) {
        match pull {
            Pull::Start(_) | Pull::Tap(_) => return,
            Pull::Move(way) => self.pulled = way.y.max(px(0.0)),
            Pull::End { way, speed } if way.y > px(LET_GO) || speed.y > THROW => self.presence.set(false),
            Pull::End { .. } => self.pulled = px(0.0),
        }
        cx.notify();
    }
}

impl Render for Sheet {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let page = div().absolute().inset_0();
        let Some(look) = self.presence.look(cx) else { return page };
        look.follow(window);
        let theme = cx.global::<Theme>().clone();
        let below = window.insets().safe_area.bottom;
        let height = px(HANDLE + ENTRY * self.entries.len() as f32 + MARGIN);
        let hidden = (height + below + px(MARGIN)) * (1.0 - look.value) + self.pulled;
        let this = cx.weak_entity();
        let entries = self.entries.iter().enumerate().map(|(index, entry)| {
            let act = entry.act.clone();
            let pressed = theme.chip;
            div()
                .id(index)
                .role(Role::MenuItem)
                .aria_label(entry.name.clone())
                .occlude()
                .h(px(ENTRY))
                .px_4()
                .flex()
                .items_center()
                .gap_4()
                .active(move |entry| entry.bg(pressed))
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.close(cx);
                    act(window, cx);
                }))
                .child(entry.icon.view(24.0, theme.text))
                .child(div().text_size(px(16.0)).child(entry.name.clone()))
        });
        page.child(
            div()
                .id("shade")
                .role(Role::Button)
                .aria_label("Close")
                .absolute()
                .inset_0()
                .occlude()
                .bg(black(0.6 * look.value))
                .on_click(cx.listener(|this, _, _, cx| this.close(cx))),
        )
        .child(
            div()
                .absolute()
                .left(px(MARGIN))
                .right(px(MARGIN))
                .bottom(below + px(MARGIN) - hidden)
                .h(height)
                .occlude()
                .overflow_hidden()
                .rounded(px(12.0))
                .bg(theme.menu)
                .child(self.finger.area(move |pull, _, cx| {
                    let _ = this.update(cx, |this, cx| this.on_pull(pull, cx));
                }))
                .child(
                    div()
                        .h(px(HANDLE))
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(div().w(px(36.0)).h(px(4.0)).rounded_full().bg(theme.outline)),
                )
                .children(entries),
        )
    }
}

use std::time::Duration;

use ferristube_ui::icons::Icon;
use ferristube_ui::motion::Presence;
use ferristube_ui::theme::Theme;
use gpui::prelude::*;
use gpui::{
    AnyElement, Context, Div, FontWeight, Pixels, Role, SharedString, Stateful, StyleRefinement, Window, div, px,
    relative,
};

use super::{Watch, WatchEvent};
use crate::touch::{Finger, Pull};

const OPEN: Duration = Duration::from_millis(250);
const CLOSE: Duration = Duration::from_millis(200);
const HEADER: f32 = 56.0;
const BUTTON: f32 = 48.0;
// Pulled down this far, or thrown this fast in pixels per second, it goes away.
const LET_GO: f32 = 80.0;
const THROW: f32 = 600.0;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PanelKind {
    #[default]
    Description,
    Comments,
    Chapters,
    Transcript,
}

// Comes up from below and covers the page, but not the video.
pub struct Panel {
    pub kind: PanelKind,
    presence: Presence,
    finger: Finger,
    pulled: Pixels,
}

impl Default for Panel {
    fn default() -> Self {
        Self {
            kind: PanelKind::default(),
            presence: Presence::hidden().lasting(OPEN, CLOSE),
            finger: Finger::default(),
            pulled: px(0.0),
        }
    }
}

impl Watch {
    pub fn has_panel(&self) -> bool {
        self.panel.presence.is_shown()
    }

    pub fn show_chapters(&mut self, cx: &mut Context<Self>) {
        self.show_panel(PanelKind::Chapters, cx);
    }

    pub(super) fn show_panel(&mut self, kind: PanelKind, cx: &mut Context<Self>) {
        self.panel.kind = kind;
        self.panel.pulled = px(0.0);
        self.panel.presence.set(true);
        cx.emit(WatchEvent::PanelMoved);
        cx.notify();
    }

    pub fn close_panel(&mut self, cx: &mut Context<Self>) {
        if self.has_panel() {
            self.panel.presence.set(false);
            cx.emit(WatchEvent::PanelMoved);
            cx.notify();
        }
    }

    // One step: from the replies to the comments, and then out.
    pub fn go_back(&mut self, cx: &mut Context<Self>) {
        self.panel.pulled = px(0.0);
        let is_done = self.panel.kind == PanelKind::Comments
            && self.comments.update(cx, |comments, cx| comments.close_replies(cx));
        if !is_done {
            self.close_panel(cx);
        }
        cx.notify();
    }

    // Follows the back gesture, from 0 to 1.
    pub fn lean_panel(&mut self, share: f32, cx: &mut Context<Self>) {
        self.panel.pulled = px(LET_GO * share);
        cx.notify();
    }

    fn on_panel_pull(&mut self, pull: Pull, cx: &mut Context<Self>) {
        match pull {
            Pull::Down | Pull::Start(_) | Pull::Tap(_) | Pull::Lost => return,
            Pull::Move(way) => self.panel.pulled = way.y.max(px(0.0)),
            Pull::End { way, speed } if way.y > px(LET_GO) || speed.y > THROW => self.close_panel(cx),
            Pull::End { .. } => self.panel.pulled = px(0.0),
        }
        cx.notify();
    }

    pub(super) fn render_panel(&self, window: &Window, cx: &Context<Self>) -> Option<impl IntoElement + use<>> {
        let look = self.panel.presence.look(cx)?;
        look.follow(window);
        let theme = cx.global::<Theme>();
        let has_replies = self.panel.kind == PanelKind::Comments && self.comments.read(cx).has_replies_open();
        let (title, body): (SharedString, AnyElement) = match self.panel.kind {
            PanelKind::Description => ("Description".into(), self.render_description(window, cx).into_any_element()),
            PanelKind::Chapters => ("Chapters".into(), self.render_chapters(window, cx).into_any_element()),
            PanelKind::Transcript => ("Transcript".into(), self.render_transcript(window, cx)),
            PanelKind::Comments => {
                let title = if has_replies { "Replies".into() } else { self.comments.read(cx).title() };
                let view = self.comments.clone().cached(StyleRefinement::default().size_full());
                (title, view.into_any_element())
            }
        };
        let this = cx.weak_entity();
        let hidden = 1.0 - look.value;
        Some(
            div().absolute().inset_0().overflow_hidden().child(
                div().absolute().left_0().size_full().top(relative(hidden)).child(
                    div()
                        .absolute()
                        .top(self.panel.pulled)
                        .left_0()
                        .size_full()
                        .occlude()
                        .rounded_t(px(12.0))
                        .bg(theme.background)
                        .border_t_1()
                        .border_color(theme.outline)
                        .flex()
                        .flex_col()
                        .child(
                            div()
                                .relative()
                                .flex_none()
                                .h(px(HEADER))
                                .pl_4()
                                .flex()
                                .items_center()
                                .child(self.panel.finger.area(move |pull, _, cx| {
                                    let _ = this.update(cx, |this, cx| this.on_panel_pull(pull, cx));
                                }))
                                .when(has_replies, |header| {
                                    header.child(
                                        header_button("panel-back", Icon::Back, "Back", theme)
                                            .ml(px(-12.0))
                                            .on_click(cx.listener(|this, _, _, cx| this.go_back(cx))),
                                    )
                                })
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .truncate()
                                        .text_size(px(18.0))
                                        .font_weight(FontWeight::BOLD)
                                        .child(title),
                                )
                                .child(
                                    header_button("panel-close", Icon::Close, "Close", theme)
                                        .on_click(cx.listener(|this, _, _, cx| this.close_panel(cx))),
                                ),
                        )
                        .child(div().flex_1().min_h_0().child(body)),
                ),
            ),
        )
    }
}

fn header_button(id: &'static str, icon: Icon, label: &'static str, theme: &Theme) -> Stateful<Div> {
    let pressed = theme.chip;
    div()
        .id(id)
        .role(Role::Button)
        .aria_label(label)
        .occlude()
        .flex_none()
        .size(px(BUTTON))
        .flex()
        .items_center()
        .justify_center()
        .rounded_full()
        .active(move |button| button.bg(pressed))
        .child(icon.view(24.0, theme.text))
}

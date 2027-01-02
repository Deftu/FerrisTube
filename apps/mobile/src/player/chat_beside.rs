use std::mem::replace;
use std::time::Duration;

use ferristube_text as text;
use ferristube_ui::icons::Icon;
use ferristube_ui::motion::{APPEAR, Transition};
use ferristube_ui::theme::Theme;
use gpui::prelude::*;
use gpui::{Context, Div, FontWeight, Move, Pixels, Stateful, Window, div, moved, point, px};

use super::Player;
use super::controls::{TOP_ICON, button};
use crate::piece::filled;
use crate::settings::Settings;
use crate::top_bar::icon_button;

// Of the screen's width, and how wide it is at least and at most. All of it is guessed.
const SHARE: f32 = 0.36;
const WIDTHS: (f32, f32) = (280.0, 400.0);
const SLIDES: Duration = Duration::from_millis(250);
const SIDE: f32 = 12.0;

// The chat of a stream at the right of its video, which makes room for it. Only in full screen on its side.
pub struct ChatBeside {
    is_on: bool,
    is_sideways: bool,
    pub shown: Transition,
    width: Pixels,
}

impl Default for ChatBeside {
    fn default() -> Self {
        Self { is_on: false, is_sideways: false, shown: Transition::at(0.0), width: px(0.0) }
    }
}

impl ChatBeside {
    // What the video leaves free.
    pub fn room(&self) -> Pixels {
        self.width * self.shown.value()
    }

    pub fn is_on(&self) -> bool {
        self.is_on
    }
}

impl Player {
    // From the right edge of the screen, for whoever writes in it.
    pub fn chat_width(&self) -> Option<Pixels> {
        self.chat.is_on.then_some(self.chat.width)
    }

    pub(super) fn can_show_chat(&self) -> bool {
        self.is_full() && self.chat.is_sideways && self.of_page.has_open_chat && self.video.is_some()
    }

    // Belongs in every render, after full screen is known.
    pub(super) fn follow_chat(&mut self, window: &Window, cx: &Context<Self>) {
        let size = window.viewport_size();
        let is_sideways = size.width > size.height;
        let has_stayed = replace(&mut self.chat.is_sideways, is_sideways) && is_sideways;
        let is_wanted = cx.global::<Settings>().on_phone.has_chat_beside;
        let is_on = is_wanted && !self.outside.is_small && self.can_show_chat();
        self.chat.width = (size.width * SHARE).clamp(px(WIDTHS.0), px(WIDTHS.1)) + window.insets().safe_area.right;
        let was_on = replace(&mut self.chat.is_on, is_on);
        let to = f32::from(u8::from(is_on));
        // The system moves the whole screen as the phone turns, so nothing has to slide then.
        if !has_stayed || cx.reduce_motion() {
            self.chat.shown = Transition::at(to);
        } else if was_on != is_on {
            self.chat.shown.go(to, SLIDES, APPEAR);
        }
    }

    pub(super) fn toggle_chat(&mut self, cx: &mut Context<Self>) {
        Settings::change(
            |settings| {
                let is_wanted = &mut settings.on_phone.has_chat_beside;
                *is_wanted = !*is_wanted;
            },
            cx,
        );
        cx.notify();
    }

    pub(super) fn render_chat_button(&self, cx: &Context<Self>) -> Option<Stateful<Div>> {
        self.can_show_chat().then(|| {
            let is_replay = self.watch.read(cx).chat().read(cx).is_replay();
            let label = if is_replay { text::chat::TITLE_REPLAY } else { text::chat::TITLE };
            button("full-chat", Icon::Forum, label.get(), TOP_ICON).aria_selected(self.chat.is_on).on_click(
                cx.listener(|this, _, _, cx| {
                    this.toggle_chat(cx);
                    this.show_controls(cx);
                }),
            )
        })
    }

    pub(super) fn render_chat_beside(&self, window: &Window, cx: &Context<Self>) -> Option<Div> {
        let shown = self.chat.shown.value();
        if shown <= 0.0 {
            return None;
        }
        let (theme, chat) = (cx.global::<Theme>(), self.watch.read(cx).chat());
        // Above a keyboard, there's only room for the messages.
        let has_header = window.keyboard().bottom <= px(0.0);
        let header = has_header.then(|| {
            let title = div().flex_1().min_w_0().truncate().text_size(px(16.0)).font_weight(FontWeight::MEDIUM);
            div()
                .flex_none()
                .w_full()
                .pl(px(SIDE))
                .flex()
                .items_center()
                .child(title.child(chat.read(cx).title()))
                .child(
                    icon_button("close-chat", Icon::Close, text::chat::CLOSE.get(), 24.0, theme)
                        .on_click(cx.listener(|this, _, _, cx| this.toggle_chat(cx))),
                )
        });
        let panel = div()
            .size_full()
            .occlude()
            .pr(window.insets().safe_area.right)
            .flex()
            .flex_col()
            .bg(theme.background)
            .text_color(theme.text)
            .children(header)
            .child(div().relative().flex_1().min_h_0().w_full().child(filled(chat)));
        let away = Move { shift: point(self.chat.width * (1.0 - shown), px(0.0)), ..Move::default() };
        let place = div().absolute().top_0().right_0().h_full().w(self.chat.width).overflow_hidden();
        Some(place.child(moved(panel, away)))
    }
}

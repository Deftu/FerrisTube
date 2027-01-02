use ferristube_text as text;
use gpui::prelude::*;
use gpui::{ClickEvent, Context, Div, MouseButton, SharedString, Stateful, Window, div, px};

use super::super::WatchPage;
use super::super::queue_panel::{Beside, Room};
use super::Panel;
use crate::icons::Icon;
use crate::theme::Theme;

const RIGHT: f32 = 12.0;
const CLOSE_INSET: f32 = 8.0;
// Of the panel, what the queue can have even if the playlist needs more than the rest.
const QUEUE_SHARE: f32 = 0.5;
// Between the two.
const LINE: f32 = 1.0;

impl WatchPage {
    pub(super) fn has_lists(&self, cx: &Context<Self>) -> bool {
        self.queue_panel.read(cx).is_shown() || self.playlist.read(cx).is_open()
    }

    // What the button for the queue and the playlist says. Nothing without either.
    fn lists_label(&self, cx: &Context<Self>) -> Option<SharedString> {
        if self.queue_panel.read(cx).is_shown() {
            return Some(text::queue::TITLE.get().into());
        }
        self.playlist.read(cx).label(cx)
    }

    pub(super) fn render_lists_button(&self, cx: &Context<Self>) -> Option<Stateful<Div>> {
        let player = self.player.read(cx);
        let opacity = player.extras();
        if opacity <= 0.0 || self.details.is_none() {
            return None;
        }
        let label = self.lists_label(cx)?;
        Some(
            player
                .corner_button("lists-button", Icon::Playlist, label)
                .absolute()
                .top(px(player.free_corner(cx)))
                .right(px(RIGHT))
                .opacity(opacity)
                .on_mouse_down(MouseButton::Left, |_, window, cx| {
                    cx.stop_propagation();
                    // The keys stay with the player.
                    window.prevent_default();
                })
                .on_click(cx.listener(|this, event: &ClickEvent, window, cx| {
                    cx.stop_propagation();
                    this.toggle_lists(event.is_keyboard(), window, cx);
                })),
        )
    }

    fn toggle_lists(&mut self, is_by_keyboard: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.toggle_panel(Panel::Lists, cx);
        if self.full_screen.presence.is_shown() {
            self.playlist.update(cx, |playlist, _| playlist.is_in_full_screen = true);
            self.reveal_playing(cx);
            self.full_screen.close = is_by_keyboard.then(|| cx.focus_handle());
            self.full_screen.is_focus_wanted = is_by_keyboard && !self.focus_lists(window, cx);
        }
    }

    pub(super) fn reveal_playing(&self, cx: &mut Context<Self>) {
        self.queue_panel.update(cx, |queue, cx| queue.reveal_current(cx));
        self.playlist.update(cx, |playlist, cx| playlist.reveal_current(cx));
    }

    // Returns false if there is no list to see in full screen.
    pub fn focus_lists(&self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let full_screen = &self.full_screen;
        if full_screen.panel != Some(Panel::Lists) || !full_screen.presence.is_shown() {
            return false;
        }
        let queue = self.queue_panel.read(cx);
        if queue.is_shown() {
            window.focus(&queue.focus.clone(), cx);
            return true;
        }
        self.playlist.update(cx, |playlist, cx| playlist.focus_current(window, cx))
    }

    pub(super) fn render_lists(&self, height: f32, window: &Window, cx: &mut Context<Self>) -> Div {
        let theme = cx.global::<Theme>().clone();
        let has_playlist = self.playlist.read(cx).is_open();
        let rest = self.playlist.update(cx, |playlist, _| {
            playlist.is_in_full_screen = true;
            height - playlist.whole_height() - LINE
        });
        let max_height = if has_playlist { rest.max(height * QUEUE_SHARE) } else { height };
        let room = Room { max_height, beside: Beside::FullScreen };
        let queue_height = self.queue_panel.update(cx, |queue, cx| queue.fit(room, false, window, cx));
        self.playlist.update(cx, |playlist, _| playlist.max_height = height - queue_height - LINE);
        let has_queue = self.queue_panel.read(cx).is_shown();
        let playlist = has_playlist.then(|| {
            div().when(has_queue, |list| list.border_t_1().border_color(theme.outline)).child(self.playlist.clone())
        });
        div()
            .relative()
            .size_full()
            // Below the header, which is clear there, so that Tab gets to it before the list.
            .child(self.render_close_button(&theme, cx).absolute().top(px(CLOSE_INSET)).right(px(CLOSE_INSET)))
            .children(has_queue.then(|| self.queue_panel.clone()))
            .children(playlist)
    }
}

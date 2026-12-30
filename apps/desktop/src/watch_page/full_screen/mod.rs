mod below;
mod buttons;
mod lists;
mod panel;

use std::mem::take;

use gpui::prelude::*;
use gpui::{
    AnyElement, Context, Direction, FocusHandle, KeyDownEvent, ScrollHandle, StyleRefinement, Window, div, point, px,
};

pub(super) use self::panel::Panel;
use super::WatchPage;
use crate::autoscroll::Scroller;
use crate::motion::Presence;
use crate::player::Cover;
use crate::shortcuts::Shortcut;

// What the page shows around the video while that fills the display.
pub(super) struct FullScreen {
    panel: Option<Panel>,
    presence: Presence,
    panel_scroll: ScrollHandle,
    below: ScrollHandle,
    is_used: bool,
    // Of the panel that was opened with the keys. It takes the focus once.
    close: Option<FocusHandle>,
    is_focus_wanted: bool,
}

// What may be offered at all.
#[derive(Clone, Copy)]
pub(super) struct Offer {
    pub has_related: bool,
    pub has_comments: bool,
    pub has_chat: bool,
    pub has_extensions: bool,
}

impl Default for FullScreen {
    fn default() -> Self {
        Self {
            panel: None,
            presence: Presence::panel(),
            panel_scroll: ScrollHandle::new(),
            below: ScrollHandle::new(),
            is_used: false,
            close: None,
            is_focus_wanted: false,
        }
    }
}

impl FullScreen {
    pub fn shows_description(&self) -> bool {
        self.is_used && self.panel == Some(Panel::Description)
    }

    fn scrolled(&self) -> f32 {
        -f32::from(self.below.offset().y)
    }

    // The same once it has stopped moving. What somebody has just closed counts as closed.
    fn scrolls_to(&self) -> f32 {
        -f32::from(self.below.target_offset().y)
    }
}

impl WatchPage {
    pub(super) fn reset_full_screen(&mut self, cx: &mut Context<Self>) {
        if self.full_screen.is_used {
            self.full_screen = FullScreen::default();
            self.reveal_playing(cx);
            self.player.update(cx, |player, _| player.set_cover(Cover::default()));
        }
    }

    // Returns false outside of full screen.
    pub(super) fn toggle_cards_in_full_screen(&mut self, is_by_keyboard: bool, cx: &mut Context<Self>) -> bool {
        if self.full_screen.is_used {
            self.full_screen.close = is_by_keyboard.then(|| cx.focus_handle());
            self.full_screen.is_focus_wanted = is_by_keyboard;
            self.toggle_panel(Panel::Cards, cx);
        }
        self.full_screen.is_used
    }

    // For the next video, which starts without anything over it. The lists are about more than one video.
    pub(super) fn uncover(&mut self) {
        if self.full_screen.panel != Some(Panel::Lists) {
            self.full_screen.presence.set(false);
        }
        self.full_screen.below.set_offset(point(px(0.0), px(0.0)));
    }

    pub(super) fn render_full_screen(
        &mut self,
        mut offer: Offer,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        self.full_screen.is_used = true;
        let view = window.viewport_size();
        let (width, height) = (f32::from(view.width), f32::from(view.height));
        let is_known = self.details.is_some();
        offer.has_related &= is_known && !self.player.read(cx).is_in_ad() && !self.related.read(cx).is_empty();
        offer.has_comments &= is_known;
        let panel = self.shown_panel(offer, cx);
        let panel_width = panel.map_or(0.0, |(_, look)| (panel::WIDTH * look.value).min(width / 2.0));
        let stage = width - panel_width;

        if !offer.has_related {
            self.full_screen.below.set_offset(point(px(0.0), px(0.0)));
        }
        let scrolled = self.full_screen.scrolled();
        let cover = Cover {
            share: (scrolled / height).clamp(0.0, 1.0),
            height: scrolled,
            has_title: is_known,
            has_buttons: is_known,
            corner: if is_known && self.has_lists(cx) { self.player.read(cx).corner_end(cx) } else { 0.0 },
        };
        self.player.update(cx, |player, _| player.set_cover(cover));
        let up_next = self.up_next.read(cx).is_open().then(|| self.up_next.clone());
        if up_next.is_some() {
            self.up_next.update(cx, |up_next, _| {
                up_next.player_height = height;
                up_next.radius = 0.0;
            });
        }
        // A busy chat redraws the page many times a second, and the controls don't change with it.
        let is_still = scrolled == 0.0 && panel.is_some_and(|(panel, look)| panel == Panel::Chat && !look.is_running);
        let player = match is_still {
            true => self.player.clone().cached(StyleRefinement::default().size_full()).into_any_element(),
            false => self.player.clone().into_any_element(),
        };
        if take(&mut self.full_screen.is_focus_wanted)
            && let Some(close) = &self.full_screen.close
        {
            window.focus(close, cx);
        }
        let below = offer.has_related.then(|| self.render_below(stage, view, cx));
        let title = self.render_full_screen_title(stage, cx);
        let buttons = self.render_full_screen_buttons(offer, scrolled, cx);
        let lists_button = self.render_lists_button(cx);
        let arrow = offer.has_related.then(|| self.render_arrow(stage, scrolled, cx)).flatten();
        let panel = panel.map(|(panel, look)| {
            look.follow(window);
            self.render_panel(panel, height, window, cx).into_any_element()
        });
        div()
            .size_full()
            .flex()
            .child(
                div()
                    .relative()
                    // Everything on it belongs to the player, except for the other videos.
                    .direction(Direction::LeftToRight)
                    .flex_none()
                    .w(px(stage))
                    .h_full()
                    .overflow_hidden()
                    .child(player)
                    .children(up_next)
                    .children(below)
                    .children(title)
                    .children(buttons)
                    .children(lists_button)
                    .children(arrow),
            )
            .children(panel.map(|panel| div().flex_none().w(px(panel_width)).h_full().overflow_hidden().child(panel)))
            .children(self.details.as_ref().and_then(|details| details.share.clone()))
            .into_any_element()
    }

    // Returns false for keys that belong to the player.
    pub fn on_full_screen_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if !window.is_fullscreen() || !self.full_screen.is_used || self.player.read(cx).has_something_open() {
            return false;
        }
        let keystroke = &event.keystroke;
        let is_below_open = self.full_screen.scrolls_to() >= 1.0;
        if Shortcut::of(keystroke) == Some(Shortcut::Close) {
            if is_below_open {
                self.close_below(window, cx);
            } else if self.full_screen.presence.is_shown() {
                self.close_panel(cx);
            } else {
                return false;
            }
            return true;
        }
        match keystroke.key.as_str() {
            "pagedown" if !is_below_open => self.open_below(window, cx),
            "pagedown" | "pageup" | "up" | "down" | "home" | "end" if is_below_open => {
                return Scroller::Page(self.full_screen.below.clone()).scroll_by_key(keystroke, window, cx);
            }
            "pageup" => {}
            _ => return false,
        }
        true
    }
}

use ferristube_phone_sys::{Haptic, announce, haptic, shows_copies};
use ferristube_text as text;
use ferristube_ui::clock;
use ferristube_ui::icons::Icon;
use gpui::prelude::*;
use gpui::{App, ClipboardItem, Context, Div, Edges, Pixels, SharedString, div, px};

use super::controls::{FULL_BUTTON, FULL_ICON, TIME_TEXT, glass, layout};
use super::{Player, PlayerEvent, Stage};
use crate::letters::{beside, scaled};
use crate::settings::Settings;

// Between the buttons at the right end of the row with the time, and from them to what is on their left.
pub const GAP: f32 = 8.0;
// What the name of a chapter needs at least.
const CHAPTER: f32 = 72.0;
// Around the time in its pill, and between its parts.
const AROUND_TIME: f32 = 24.0;
// The same for a live stream, with the dot.
const AROUND_LIVE: f32 = 30.0;

// Which of the two buttons there are.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub struct Copies {
    link: bool,
    at_time: bool,
}

impl Copies {
    // With the space beside each of them.
    pub fn width(self) -> f32 {
        f32::from(u8::from(self.link) + u8::from(self.at_time)) * (FULL_BUTTON + GAP)
    }
}

// A little more than these signs take up, without laying them out.
fn width_of(text: &str, letters: f32) -> f32 {
    let share = |sign: char| match sign {
        '0'..='9' => 0.58,
        sign if sign.is_alphabetic() => 0.64,
        _ => 0.4,
    };
    text.chars().map(share).sum::<f32>() * scaled(letters)
}

impl Player {
    fn wanted_copies(&self, cx: &App) -> Copies {
        // The button that skips a part takes the same place.
        if !matches!(self.stage, Stage::Video) || self.video.is_none() || self.screen().is_none() || self.has_prompt() {
            return Copies::default();
        }
        let wanted = &cx.global::<Settings>().on_phone;
        // At the live edge, everybody sees something else at that time.
        let is_live = self.is_live() && self.is_at_edge();
        Copies { link: wanted.has_copy_link, at_time: wanted.has_copy_link_at_time && !is_live }
    }

    // The time and the chapter go first. The link alone is also in the video's menu, so that one makes room for the other.
    pub(super) fn copies(&self, room: Edges<Pixels>, cx: &App) -> Copies {
        let mut copies = self.wanted_copies(cx);
        let Some(spot) = self.spot.filter(|_| copies != Copies::default()) else { return copies };
        let place = layout(self.is_full());
        let times = &self.times;
        let taken = if self.is_live() {
            width_of(text::player::PREMIERE.get(), TIME_TEXT).max(width_of(text::player::LIVE.get(), TIME_TEXT))
                + width_of(&times.place, TIME_TEXT)
                + AROUND_LIVE
        } else {
            // It gets as long as the video's length on the way.
            let longest = width_of(&times.length, TIME_TEXT).max(width_of(&times.place, TIME_TEXT));
            longest * 2.0 + width_of("/", TIME_TEXT) + AROUND_TIME
        };
        let chapter = if times.chapter.is_some() && !self.is_live() { beside(TIME_TEXT, CHAPTER) + GAP } else { 0.0 };
        let row = f32::from(spot.picture.size.width - room.left - room.right) - place.time_side - place.full_side;
        let free = row - FULL_BUTTON - GAP - taken - chapter;
        if copies.width() > free && copies.at_time {
            copies.link = false;
        }
        if copies.width() > free { Copies::default() } else { copies }
    }

    pub(super) fn render_copies(&self, copies: Copies, room: Edges<Pixels>, cx: &Context<Self>) -> Option<Div> {
        let place = layout(self.is_full());
        let button = |id, icon, label, is_at_time: bool| {
            glass(id, icon, label, FULL_BUTTON, FULL_ICON)
                .occlude()
                .on_click(cx.listener(move |this, _, _, cx| this.copy_link(is_at_time, cx)))
        };
        let link = copies.link.then(|| button("copy-link", Icon::Link, text::common::COPY_LINK.get(), false));
        let at_time =
            copies.at_time.then(|| button("copy-link-at-time", Icon::LinkTime, text::player::COPY_LINK_AT.get(), true));
        (copies != Copies::default()).then(|| {
            div()
                .absolute()
                .right(room.right + px(place.full_side + FULL_BUTTON + GAP))
                .bottom(room.bottom + px(place.bar + place.full))
                .flex()
                .gap(px(GAP))
                .children(link)
                .children(at_time)
        })
    }

    fn copy_link(&mut self, is_at_time: bool, cx: &mut Context<Self>) {
        let Some(video) = &self.video else { return };
        let address = video.short_address();
        let position = self.status().filter(|_| is_at_time).map_or(0.0, |status| status.position);
        #[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "no video is that long")]
        let seconds = position.max(0.0) as u64;
        let (address, said) = match seconds {
            0 => (address, SharedString::from(text::common::LINK_COPIED.get())),
            seconds => (format!("{address}?t={seconds}"), text::player::link_copied_at(&clock(position)).into()),
        };
        cx.write_to_clipboard(ClipboardItem::new_string(address));
        haptic(Haptic::Tick);
        if !shows_copies() {
            announce(&said);
            cx.emit(PlayerEvent::Say(said));
        }
        self.show_controls(cx);
    }
}

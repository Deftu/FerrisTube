use std::time::Duration;

use ferristube_backend::{Word, word, word_or};
use ferristube_innertube::LikeStatus;
use ferristube_player::{Phase, Status};
use ferristube_text::{self as text, Text};
use ferristube_tidy::Part;
use ferristube_ui::captions::Captioned;
use ferristube_ui::icons::Icon;
use ferristube_ui::theme::{AD_PROGRESS, BRAND, black, white};
use gpui::prelude::*;
use gpui::{
    App, ClickEvent, Context, Div, Edges, FontWeight, Pixels, Role, SharedString, Size, Stateful, TimedTransformation,
    Toggled, Transformation, Window, div, linear_color_stop, linear_gradient, px, relative, rgb, size,
};

use super::copies::GAP;
use super::{Player, Stage};
use crate::letters::{around, grown};
use crate::press::Touchable;
use crate::settings::Settings;
use crate::tools::hides;
use crate::user_extensions::render_marks;
use crate::watch::Watch;

pub const SHOW: Duration = Duration::from_millis(200);
pub const HIDE: Duration = Duration::from_millis(150);
pub const GRIP: Duration = Duration::from_millis(120);
pub const PLAY: f32 = 56.0;
pub const BUTTON: f32 = 48.0;
const SPINNER: f32 = 48.0;
const UNDER_SPINNER: f32 = 6.0;
const TURN: Duration = Duration::from_millis(1100);
// Previous and next, and how far their middles are from that of play.
const STEP: f32 = 40.0;
const TO_STEP: f32 = 112.0;
pub const FULL_BUTTON: f32 = 36.0;
// Behind a button or a word on the picture.
pub const GLASS: f32 = 0.35;
// Icons are larger than what they show, as each one has some room around it.
pub const PLAY_ICON: f32 = 58.0;
const PAUSE_ICON: f32 = 50.0;
// How small one of them is while the other one takes its place.
const LEAST_ICON: f32 = 0.6;
pub const TURNS: Duration = Duration::from_millis(150);
const STEP_ICON: f32 = 32.0;
pub const TOP_ICON: f32 = 26.0;
const CAPTIONS_ICON: f32 = 28.0;
pub const FULL_ICON: f32 = 26.0;
const SAVE_ICON: f32 = 28.0;
// From the lower edge to the row of what the page has, in full screen.
const DEEDS: f32 = 12.0;
// From the upper edge to the row there.
const TOP_ROW: f32 = 2.0;
// The dark that lies behind that row, and where it ends, as a share of the height.
const SHADE: f32 = 0.65;
const SHADE_END: f32 = 0.55;
const TITLE: f32 = 16.0;
const TIME: f32 = 20.0;
pub const TIME_TEXT: f32 = 12.0;
// The bar, on the page and in full screen, and how much thicker a finger makes it.
const BAR: f32 = 2.0;
const FULL_BAR: f32 = 4.0;
const GRIPPED_BAR: f32 = 2.0;
const KNOB: f32 = 12.0;
const GRIPPED_KNOB: f32 = 6.0;
// Above and below the bar, for the finger.
pub const REACH: f32 = 20.0;
pub const REACH_BELOW: f32 = 12.0;
// Beyond both ends in full screen, where the bar stops before the edges.
const REACH_ENDS: f32 = 20.0;
// Of something that is there but does nothing now.
const OFF: f32 = 0.4;
const SWITCH_WIDTH: f32 = 36.0;
const SWITCH: f32 = 14.0;
const SWITCH_KNOB: f32 = 20.0;

// Where things are, from the edges of the room they have.
pub struct Layout {
    // The bar's lower edge.
    pub bar: f32,
    pub bar_height: f32,
    // From the bar's edge to the time, and to the button for full screen.
    time: f32,
    pub time_side: f32,
    pub full: f32,
    pub full_side: f32,
    // The buttons on top begin that much further out, as their icons have room around them.
    top_side: f32,
}

const ON_PAGE: Layout =
    Layout { bar: 0.0, bar_height: BAR, time: 18.0, time_side: 6.0, full: 12.0, full_side: 8.0, top_side: 0.0 };
// The system takes swipes at the lower edge for itself, so the bar is well above it.
const IN_FULL: Layout =
    Layout { bar: 71.0, bar_height: FULL_BAR, time: 19.0, time_side: 0.0, full: 13.0, full_side: 0.0, top_side: -12.0 };

// Of the row with the time.
pub fn time_height() -> f32 {
    grown(TIME, &[(TIME_TEXT, 16.0)])
}

pub fn layout(is_full: bool) -> &'static Layout {
    if is_full { &IN_FULL } else { &ON_PAGE }
}

impl Player {
    pub(super) fn play_icon(&self, status: Option<&Status>) -> (Icon, Text) {
        match status.map(|status| status.phase) {
            Some(Phase::Ended) if matches!(self.stage, Stage::Video) => (Icon::Replay, text::player::REPLAY),
            Some(Phase::Playing | Phase::Buffering) => (Icon::Pause, text::player::PAUSE),
            None if !self.is_held_back => (Icon::Pause, text::player::PAUSE),
            _ => (Icon::Play, text::player::PLAY),
        }
    }

    pub(super) fn is_waiting(&self, status: Option<&Status>) -> bool {
        match &self.stage {
            Stage::Failed { .. } | Stage::Upcoming(_) => false,
            Stage::Loading => true,
            Stage::Ad | Stage::Video => status.is_none_or(|status| status.phase == Phase::Buffering),
        }
    }

    // Over the video across the page. `opacity` is above 0. The picture can be larger than what is free of the system's
    // bars and the camera, which `room` is.
    pub(super) fn render_controls(
        &self,
        status: Option<&Status>,
        opacity: f32,
        room: Edges<Pixels>,
        cx: &Context<Self>,
    ) -> impl IntoElement + use<> {
        let is_full = self.is_full();
        let place = layout(is_full);
        let side = px(place.top_side);
        let shade = linear_gradient(180.0, linear_color_stop(black(SHADE), 0.0), linear_color_stop(black(0.0), 1.0));
        let full = match is_full {
            true => (Icon::FullscreenExit, text::player::LEAVE_FULL.get().into()),
            false => (Icon::Fullscreen, word(Word::FullScreen, cx)),
        };
        let full = glass("full-screen", full.0, full.1, FULL_BUTTON, FULL_ICON)
            .occlude()
            .absolute()
            .right(room.right + px(place.full_side))
            .bottom(room.bottom + px(place.bar + place.full))
            .on_click(cx.listener(move |this, _, _, cx| this.set_full(!is_full, cx)));
        let copies = self.copies(room, cx);
        let row = div()
            .absolute()
            .left(room.left + px(place.time_side))
            .right(room.right + px(place.full_side + FULL_BUTTON + copies.width() + GAP))
            .bottom(room.bottom + px(place.bar + place.time))
            .h(px(time_height()))
            .flex()
            .items_center()
            .gap(px(6.0))
            .text_size(px(TIME_TEXT));
        let has_video = status.is_some() && matches!(self.stage, Stage::Video);
        div()
            .absolute()
            .inset_0()
            // While a finger seeks, there's only the bar and the picture of where it is.
            .opacity(opacity * (1.0 - self.grip.value()))
            .child(div().absolute().top_0().left_0().w_full().h(relative(SHADE_END)).bg(shade))
            .child(self.render_middle(status, cx))
            .child(
                self.render_top(has_video, cx)
                    .top(room.top + px(TOP_ROW))
                    .left(room.left + side)
                    .right(room.right + side),
            )
            .child(row.when(has_video, |row| self.fill_low_row(row, cx)))
            .children(self.render_copies(copies, room, cx))
            .child(full)
            .children((is_full && has_video).then(|| self.render_deeds(room, cx)))
    }

    // What the page has below the video, for someone who doesn't see it in full screen.
    fn render_deeds(&self, room: Edges<Pixels>, cx: &Context<Self>) -> Div {
        let rating = self.watch.read(cx).rating();
        let deed = |id, icon, label: SharedString, size, act: fn(&mut Watch, &mut Context<Watch>)| {
            button(id, icon, label, size).on_click(cx.listener(move |this, _, _, cx| {
                this.watch.update(cx, act);
                this.show_controls(cx);
            }))
        };
        let (is_liked, is_disliked) = (rating == LikeStatus::Liked, rating == LikeStatus::Disliked);
        let like = if is_liked { Icon::Liked } else { Icon::Like };
        let dislike = if is_disliked { Icon::Disliked } else { Icon::Dislike };
        let to_talk = |id, icon, label: SharedString| {
            button(id, icon, label, TOP_ICON).on_click(cx.listener(|this, _, _, cx| {
                this.set_full_off(cx);
                this.watch.update(cx, Watch::show_talk);
            }))
        };
        let (has_talk, has_chat) = (self.of_page.has_talk && !self.is_saved(), self.of_page.has_chat);
        // On its side, the screen has room for the chat beside the video.
        let chat = match self.render_chat_button(cx) {
            None if has_talk && has_chat => Some(to_talk("full-chat", Icon::Forum, text::chat::TITLE.get().into())),
            beside => beside,
        };
        let comments =
            (has_talk && !has_chat).then(|| to_talk("full-comments", Icon::Comment, word(Word::Comments, cx)));
        div()
            .absolute()
            .left(room.left)
            .bottom(room.bottom + px(DEEDS))
            .flex()
            .rounded_full()
            .bg(black(GLASS))
            .when(!hides(Part::LikeButtons, cx), |row| {
                let like = like.view(TOP_ICON, white(1.0));
                let like = match self.watch.read(cx).like_film(true, cx) {
                    Some(film) => film.view(TOP_ICON, Icon::Like.view(TOP_ICON, white(1.0)), like),
                    None => like.into_any_element(),
                };
                let like = round_button("full-like", word(Word::Like, cx)).occlude().child(like);
                let like = like.on_click(cx.listener(|this, _, _, cx| {
                    this.watch.update(cx, |watch, cx| watch.rate(LikeStatus::Liked, cx));
                    this.show_controls(cx);
                }));
                let dislike = deed("full-dislike", dislike, word(Word::Dislike, cx), TOP_ICON, |watch, cx| {
                    watch.rate(LikeStatus::Disliked, cx)
                });
                row.child(like.aria_selected(is_liked)).child(dislike.aria_selected(is_disliked))
            })
            .children(comments)
            .children(chat)
            .when(!hides(Part::SaveButton, cx), |row| {
                row.child(deed("full-save", Icon::Save, word(Word::Save, cx), SAVE_ICON, Watch::save_this))
            })
            .when(!hides(Part::ShareButton, cx), |row| {
                row.child(deed("full-share", Icon::Share, word(Word::Share, cx), SAVE_ICON, Watch::share_this))
            })
    }

    fn render_middle(&self, status: Option<&Status>, cx: &Context<Self>) -> Div {
        let play = (!self.is_slow() && !matches!(self.stage, Stage::Upcoming(_))).then(|| {
            // For screen readers. A finger goes to the area around it.
            let button = round_button("play", self.play_icon(status).1.get()).size(px(PLAY)).bg(black(GLASS));
            let turned = self.turned.value();
            let icon = |icon: Icon, share: f32| {
                let size = if icon == Icon::Pause { PAUSE_ICON } else { PLAY_ICON };
                let scale = LEAST_ICON + (1.0 - LEAST_ICON) * share;
                let icon = icon.view(size, white(1.0)).with_transformation(Transformation::scale(size_of(scale)));
                div().absolute().inset_0().flex().items_center().justify_center().opacity(share).child(icon)
            };
            let (now, before) = self.play_icons;
            let before = (turned < 1.0).then(|| icon(before, 1.0 - turned));
            button
                .relative()
                .on_click(cx.listener(|this, _, _, cx| this.toggle(cx)))
                .children(before)
                .child(icon(now, turned))
        });
        let (has_previous, has_next) = (self.has_previous(cx), self.has_next(cx));
        let previous = step(
            "previous",
            Icon::Previous,
            text::player::PREVIOUS_VIDEO.get(),
            has_previous,
            cx.listener(|this, _, _, cx| {
                this.go_back(cx);
            }),
        );
        let next = step(
            "next",
            Icon::Next,
            text::player::NEXT_VIDEO.get(),
            has_next,
            cx.listener(|this, _, _, cx| this.play_next(cx)),
        );
        let middle = div().absolute().inset_0().flex().items_center().justify_center();
        let middle = middle.gap(px(TO_STEP - (PLAY + STEP) / 2.0));
        middle.child(previous).child(div().flex_none().size(px(PLAY)).children(play)).child(next)
    }

    fn render_top(&self, has_video: bool, cx: &Context<Self>) -> Div {
        let is_full = self.is_full();
        let label = if is_full { text::player::LEAVE_FULL } else { text::player::MAKE_SMALL };
        let shrink = button("shrink", Icon::ExpandMore, label.get(), CAPTIONS_ICON).on_click(
            cx.listener(|this, _, _, cx| if this.is_full() { this.set_full(false, cx) } else { this.shrink(cx) }),
        );
        let row = div().absolute().flex().items_start().child(shrink);
        let row = match is_full {
            true => row.child(self.render_title(cx)),
            false => row.child(div().flex_1()),
        };
        if !has_video {
            return row;
        }
        row.when(!hides(Part::AutoplaySwitch, cx), |row| row.child(self.render_autoplay(cx)))
            .when(!hides(Part::ScreenshotButton, cx), |row| {
                let take = cx.listener(|this, _: &ClickEvent, _, cx| {
                    this.take_screenshot(cx);
                    this.show_controls(cx);
                });
                row.child(
                    button("screenshot", Icon::Screenshot, text::player::SCREENSHOT.get(), TOP_ICON).on_click(take),
                )
            })
            .children(self.has_other_places(cx).then(|| {
                button("play-on", Icon::Devices, text::player::PLAY_ELSEWHERE.get(), TOP_ICON)
                    .on_click(cx.listener(|this, _, _, cx| this.open_places(cx)))
            }))
            .children(self.render_cards_button(cx))
            .when(self.has_captions(), |row| {
                let is_on = self.captions.is_on;
                let captions =
                    button("captions", Icon::Captions, word(Word::Captions, cx), CAPTIONS_ICON).aria_selected(is_on);
                row.child(captions.when(!is_on, |button| button.opacity(OFF)).on_click(cx.listener(
                    |this, _, _, cx| {
                        this.toggle_captions(cx);
                        this.show_controls(cx);
                    },
                )))
            })
            .child(
                button("settings", Icon::SettingsOutline, word(Word::Settings, cx), TOP_ICON)
                    .on_click(cx.listener(|this, _, _, cx| this.open_settings(cx))),
            )
    }

    // Only in full screen, as the page says it below the video.
    fn render_title(&self, cx: &Context<Self>) -> Div {
        let video = self.video.as_ref();
        let title = video.map(|video| video.look(cx).0).unwrap_or_default();
        let channel = self.watch.read(cx).channel().map(|(_, name)| name.clone());
        let channel = channel.or_else(|| video.and_then(|video| video.channel.clone()));
        div()
            .flex_1()
            .min_w_0()
            .pl(px(9.0))
            .pr_4()
            .pt(px(11.0))
            .child(
                div().truncate().text_size(px(TITLE)).line_height(px(20.0)).font_weight(FontWeight::BOLD).child(title),
            )
            .children(channel.map(|channel| {
                div()
                    .truncate()
                    .pt(px(4.0))
                    .text_size(px(12.0))
                    .line_height(px(18.0))
                    .text_color(white(0.7))
                    .child(channel)
            }))
    }

    fn fill_low_row(&self, low: Div, cx: &Context<Self>) -> Div {
        let pill =
            || div().flex_none().h_full().px(px(8.0)).flex().items_center().gap_1().rounded_full().bg(black(GLASS));
        if self.is_live() {
            return low.child(self.render_live(cx));
        }
        let length = div().text_color(white(0.7)).child(self.times.length.clone());
        let time = pill().child(self.times.place.clone()).child(div().text_color(white(0.7)).child("/")).child(length);
        low.child(time).children(self.times.chapter.clone().filter(|_| !self.has_prompt()).map(|title| {
            pill()
                .id("chapter")
                .role(Role::Button)
                .aria_label(word(Word::Chapters, cx))
                .occlude()
                .flex_shrink_1()
                .min_w_0()
                .pr(px(4.0))
                .on_click(cx.listener(|this, _, _, cx| {
                    this.set_full_off(cx);
                    this.watch.update(cx, Watch::show_chapters);
                }))
                .child(div().min_w_0().truncate().child(title))
                .child(Icon::Forward.view(14.0, white(1.0)))
        }))
    }

    // The chapters are on the page, which has no room in full screen.
    pub(super) fn set_full_off(&mut self, cx: &mut Context<Self>) {
        if self.is_full() {
            self.set_full(false, cx);
        }
        self.controls_until = None;
        cx.notify();
    }

    fn render_autoplay(&self, cx: &Context<Self>) -> impl IntoElement + use<> {
        let is_on = cx.global::<Settings>().autoplay;
        // On, it's white and at the right. Off, it's dark.
        let (icon, ink, ground) =
            if is_on { (Icon::Play, black(1.0), white(1.0)) } else { (Icon::Pause, white(1.0), rgb(0x606060).into()) };
        let knob = div()
            .absolute()
            .top(px((SWITCH - SWITCH_KNOB) / 2.0))
            .size(px(SWITCH_KNOB))
            .rounded_full()
            .flex()
            .items_center()
            .justify_center()
            .bg(ground)
            .child(icon.view(16.0, ink));
        let knob = if is_on { knob.right_0() } else { knob.left_0() };
        div()
            .id("autoplay")
            .role(Role::Switch)
            .aria_label(word_or(
                if is_on { Word::AutoplayIsOn } else { Word::AutoplayIsOff },
                text::player::AUTOPLAY.get(),
                cx,
            ))
            .aria_toggled(if is_on { Toggled::True } else { Toggled::False })
            .occlude()
            .h(px(BUTTON))
            .px(px(10.0))
            .flex()
            .items_center()
            .on_click(cx.listener(|this, _, _, cx| this.toggle_autoplay(cx)))
            .child(div().relative().w(px(SWITCH_WIDTH)).h(px(SWITCH)).rounded_full().bg(white(0.35)).child(knob))
    }

    // Below its place is some room for the finger. `up` is how much of the controls shows, and with them the knob.
    pub(super) fn render_bar(&self, status: &Status, up: f32, left: Pixels, width: Pixels, cx: &Context<Self>) -> Div {
        let is_ad = matches!(self.stage, Stage::Ad);
        #[expect(clippy::cast_possible_truncation, reason = "a share needs no more")]
        let share = |time: f64| match is_ad {
            true => (time / status.duration.max(0.001)).clamp(0.0, 1.0) as f32,
            false => self.share_of(time),
        };
        let is_at_edge = !is_ad && self.is_live() && self.is_at_edge();
        // A stream has other times.
        let marks = (!is_ad && !self.is_live()).then(|| render_marks(status.duration, cx)).flatten();
        let played = if is_at_edge { 1.0 } else { share(self.sought.unwrap_or(status.position)) };
        let buffered = share(status.buffered).max(played);
        let grip = self.grip.value();
        let is_full = self.is_full();
        let height = layout(is_full).bar_height + GRIPPED_BAR * grip;
        let has_reach = !is_ad && self.place.is_whole();
        // The pictures of precise seeking begin right below it.
        let below = if has_reach && !self.is_precise() { REACH_BELOW } else { 0.0 };
        let round = px(if is_full { height / 2.0 } else { 0.0 });
        let part = |share: f32| div().absolute().left_0().top_0().h_full().w(relative(share)).rounded(round);
        let color = rgb(if is_ad { AD_PROGRESS } else { BRAND });
        let line = div()
            .absolute()
            .left_0()
            .bottom(px(below))
            .w_full()
            .h(px(height))
            .rounded(round)
            .bg(white(0.25))
            .child(part(buffered).bg(white(0.35)))
            .child(part(played).bg(color))
            .when(!is_ad, |bar| bar.children(self.render_marks()).children(marks));
        let knob = KNOB * up.max(grip) + GRIPPED_KNOB * grip;
        let knob = (knob > 0.0 && !is_ad && self.can_seek()).then(|| {
            // All of it stays on the bar at both ends.
            let place = (width * played - px(knob / 2.0)).min(width - px(knob)).max(px(0.0));
            let knob = div().absolute().left(place).bottom(px(below + (height - knob) / 2.0)).size(px(knob));
            knob.rounded_full().bg(color)
        });
        div()
            .absolute()
            .left_0()
            .bottom_0()
            .mb(px(-below))
            .w_full()
            .h(px(if has_reach { REACH + below } else { height }))
            .when(has_reach, |bar| {
                let ends = px(if is_full { -REACH_ENDS } else { 0.0 });
                let reach = div().absolute().top_0().h_full().left(ends).right(ends).occlude();
                bar.child(self.speak(reach, cx).child(self.bar_area(left, width, cx)))
            })
            .children(
                (!is_ad).then(|| self.render_replays(below + layout(is_full).bar_height + GRIPPED_BAR, cx)).flatten(),
            )
            .child(line)
            .children(knob)
    }

    // Below the spinner, which stays in the middle and is this large.
    pub(super) fn render_countdown(&self, size: f32, is_small: bool) -> Option<Div> {
        let countdown = self.countdown.is_on().then_some(&self.countdown)?;
        let (letters, height) = if is_small { (11.0, 18.0) } else { (13.0, 26.0) };
        let height = around(height, letters);
        let line = div()
            .id("starts-in")
            .role(Role::Label)
            .aria_label(countdown.said.clone())
            .h(px(height))
            .px_2()
            .flex()
            .items_center()
            .rounded_full()
            .bg(black(0.6))
            .text_size(px(letters))
            .child(countdown.text.clone());
        let place = div().absolute().inset_0().flex().flex_col().items_center().justify_center();
        Some(place.child(div().flex_none().h(px(height + size.min(SPINNER) + 2.0 * UNDER_SPINNER))).child(line))
    }

    pub fn render_spinner(size: f32) -> impl IntoElement + use<> {
        let turn = TimedTransformation::rotation(TURN, Transformation::default());
        let icon = Icon::Spinner.view(size.min(SPINNER), white(1.0)).with_timed_transformation(turn);
        div().absolute().inset_0().flex().items_center().justify_center().child(icon)
    }
}

// To another video. Where there's none, it keeps its place but takes no fingers.
fn step(
    id: &'static str,
    icon: Icon,
    label: &'static str,
    is_there: bool,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> Stateful<Div> {
    if is_there {
        return glass(id, icon, label, STEP, STEP_ICON).occlude().on_click(on_click);
    }
    let place = div().id(id).flex_none().size(px(STEP)).rounded_full().bg(black(GLASS));
    place.flex().items_center().justify_center().child(icon.view(STEP_ICON, white(OFF)))
}

// A button on the picture, in a dark circle.
pub fn glass(id: &'static str, icon: Icon, label: impl Into<SharedString>, size: f32, icon_size: f32) -> Stateful<Div> {
    round(id, icon, label, icon_size).size(px(size)).bg(black(GLASS))
}

pub fn button(id: &'static str, icon: Icon, label: impl Into<SharedString>, size: f32) -> Stateful<Div> {
    round(id, icon, label, size).occlude()
}

fn size_of(scale: f32) -> Size<f32> {
    size(scale, scale)
}

fn round(id: &'static str, icon: Icon, label: impl Into<SharedString>, size: f32) -> Stateful<Div> {
    round_button(id, label).child(icon.view(size, white(1.0)))
}

fn round_button(id: &'static str, label: impl Into<SharedString>) -> Stateful<Div> {
    div()
        .id(id)
        .role(Role::Button)
        .aria_label(label)
        .flex_none()
        .size(px(BUTTON))
        .flex()
        .items_center()
        .justify_center()
        .rounded_full()
        .lights_up_in(white(1.0))
}

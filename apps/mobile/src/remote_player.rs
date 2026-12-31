use std::mem::take;
use std::rc::Rc;
use std::time::Duration;

use ferristube_link::{Command, Phase, Playback};
use ferristube_ui::clock;
use ferristube_ui::icons::Icon;
use ferristube_ui::theme::{BRAND, Theme};
use gpui::prelude::*;
use gpui::{
    AnyElement, App, Context, Div, Entity, EventEmitter, FontWeight, ImageSource, Move, ObjectFit, Pixels, Role,
    ScrollHandle, SharedString, Stateful, Task, Window, div, img, moved, point, px, relative, rgb, unread,
};

use crate::computers::{Computers, Elsewhere, IdleTv, Target, Way};
use crate::letters::{Grows, are_large, grown_row};
use crate::motion::{FALL, FALL_CURVE, PICTURE, RISE, RISE_CURVE, Spring};
use crate::press::Touchable;
use crate::slide_up::{OUT, SlideUp, is_up};
use crate::tabs::bar_height;
use crate::touch::{Finger, Pull};
use crate::video_row::waiting_bar;
use crate::wide::{READ, margin, rail};

// The line above the tabs.
const LINE: f32 = 56.0;
// How much the buttons of the large one take up above the tabs.
const BUTTONS: f32 = 208.0;
const MARGIN: f32 = 8.0;
const RADIUS: f32 = 12.0;
const PICTURE_SIZE: (f32, f32) = (71.0, 40.0);
const PROGRESS: f32 = 2.0;
const BUTTON: f32 = 48.0;
// The large one.
const SIDE: f32 = 16.0;
const WIDEST: f32 = 480.0;
const PLAY: f32 = 64.0;
const TRACK: f32 = 4.0;
const KNOB: f32 = 14.0;
const REACH: f32 = 40.0;
const OFF: f32 = 0.4;
const LOUDEST: f32 = 100.0;
const TICK: Duration = Duration::from_secs(1);
// A TV plays nothing for a moment between two videos.
const BETWEEN_VIDEOS: Duration = Duration::from_secs(2);

// What plays on a computer or a TV: a line above the tabs, and a page with everything that a finger there can do.
pub struct RemotePlayer {
    computers: Entity<Computers>,
    // Something is open on the phone itself, so an offer would only be in the way.
    has_own_video: bool,
    // It keeps its words while it leaves.
    shown: Option<Rc<Elsewhere>>,
    // In its place, a TV that plays nothing.
    idle: Option<IdleTv>,
    is_there: bool,
    // The person has just moved a video there.
    is_wanted: bool,
    place: Spring,
    panel: SlideUp,
    scroll: ScrollHandle,
    seeker: Finger,
    // Where a finger holds the bar, from 0 to 1, and where it took it.
    sought: Option<f32>,
    volume: Finger,
    turned: Option<f32>,
    held: f32,
    tick: Option<Task<()>>,
    closes: Option<Task<()>>,
}

pub enum RemoteEvent {
    Queue(Target),
}

impl EventEmitter<RemoteEvent> for RemotePlayer {}

#[derive(Clone, Copy)]
enum Slider {
    Place,
    Volume,
}

impl RemotePlayer {
    pub fn new(computers: Entity<Computers>, cx: &mut Context<Self>) -> Self {
        cx.observe(&computers, |this, _, cx| this.follow(cx)).detach();
        let mut this = Self {
            computers,
            has_own_video: false,
            shown: None,
            idle: None,
            is_there: false,
            is_wanted: false,
            place: Spring::at(0.0),
            panel: SlideUp::new(),
            scroll: ScrollHandle::new(),
            seeker: Finger::default(),
            sought: None,
            volume: Finger::default(),
            turned: None,
            held: 0.0,
            tick: None,
            closes: None,
        };
        this.follow(cx);
        this
    }

    pub fn set_has_own_video(&mut self, has_own_video: bool, cx: &mut Context<Self>) {
        if self.has_own_video != has_own_video {
            self.has_own_video = has_own_video;
            self.follow(cx);
        }
    }

    // What mustn't be covered above the tabs.
    pub fn height(&self) -> Pixels {
        px(match self.is_there {
            _ if self.panel.is_open() => BUTTONS,
            true => line_height() + MARGIN,
            false => 0.0,
        })
    }

    // Now, or once the computer has said what it plays.
    pub fn open(&mut self, cx: &mut Context<Self>) {
        self.is_wanted = true;
        self.follow(cx);
    }

    pub fn is_open(&self) -> bool {
        self.panel.is_open()
    }

    pub fn close(&mut self, cx: &mut Context<Self>) {
        self.panel.close(cx);
        cx.notify();
    }

    pub fn lean(&mut self, share: f32, cx: &mut Context<Self>) {
        self.panel.lean(share);
        cx.notify();
    }

    fn follow(&mut self, cx: &mut Context<Self>) {
        let now = self.computers.read(cx).elsewhere(self.has_own_video).map(Rc::new);
        let idle = if now.is_none() { self.computers.read(cx).idle_tv(self.has_own_video) } else { None };
        let is_there = now.is_some() || idle.is_some();
        if is_there != self.is_there {
            self.is_there = is_there;
            if is_there {
                self.place.glide(1.0, RISE, RISE_CURVE, cx);
            } else {
                self.place.glide(0.0, FALL, FALL_CURVE, cx);
            }
        }
        if now.is_some() {
            self.closes = None;
        } else if idle.is_none() {
            self.closes = None;
            if self.panel.is_open() {
                self.panel.close(cx);
            }
        } else if self.panel.is_open() && self.closes.is_none() {
            self.closes = Some(cx.spawn(async move |this, cx| {
                cx.background_executor().timer(BETWEEN_VIDEOS).await;
                let _ = this.update(cx, Self::close);
            }));
        }
        if is_there {
            self.idle = idle;
        }
        if now.as_ref().is_some_and(|now| now.is_chosen) && take(&mut self.is_wanted) {
            self.panel.open(cx);
        }
        let is_running = now.as_ref().is_some_and(|now| now.playback.phase == Phase::Playing);
        if let Some(now) = now {
            self.shown = Some(now);
        }
        if !is_running {
            self.tick = None;
        } else if self.tick.is_none() {
            self.tick = Some(cx.spawn(async move |this, cx| {
                loop {
                    cx.background_executor().timer(TICK).await;
                    if this.update(cx, |_, cx| cx.notify()).is_err() {
                        return;
                    }
                }
            }));
        }
        cx.notify();
    }

    fn tell(&self, command: Command, cx: &mut Context<Self>) {
        if let Some(shown) = &self.shown {
            let target = shown.target;
            self.computers.update(cx, |computers, cx| computers.command(target, command, cx));
        }
    }

    fn bring_here(&self, cx: &mut Context<Self>) {
        if let Some(shown) = &self.shown {
            let target = shown.target;
            self.computers.update(cx, |computers, cx| computers.bring_here(target, cx));
        }
    }

    fn dismiss(&self, cx: &mut Context<Self>) {
        if let Some(shown) = &self.shown {
            let target = shown.target;
            self.computers.update(cx, |computers, cx| computers.dismiss(target, cx));
        }
    }

    // What it was told last counts until its answer is here.
    fn is_playing(&self, shown: &Elsewhere, cx: &App) -> bool {
        match self.computers.read(cx).just_told(shown.target) {
            Some(Command::Play) => true,
            Some(Command::Pause) => false,
            _ => shown.playback.phase.is_active(),
        }
    }

    fn position(&self, shown: &Elsewhere, cx: &App) -> Duration {
        match self.computers.read(cx).just_told(shown.target) {
            Some(Command::Seek { video, position }) if *video == shown.playback.video.id => *position,
            _ => shown.playback.position_now(),
        }
    }

    fn share(&self, shown: &Elsewhere, cx: &App) -> Option<f32> {
        // A TV takes no other place during an ad.
        let is_in_ad = shown.playback.phase == Phase::Ad && is_tv(shown);
        let length = shown.playback.length.filter(|length| !length.is_zero() && !is_in_ad)?;
        let share = self.sought.unwrap_or_else(|| self.position(shown, cx).as_secs_f32() / length.as_secs_f32());
        Some(share.clamp(0.0, 1.0))
    }

    fn loudness(&self, shown: &Elsewhere, cx: &App) -> f32 {
        if let Some(turned) = self.turned {
            return turned;
        }
        let percent = match self.computers.read(cx).just_told(shown.target) {
            Some(Command::Volume { percent }) => *percent,
            _ if shown.playback.is_muted => 0,
            _ => shown.playback.volume,
        };
        f32::from(percent) / LOUDEST
    }

    fn where_it_is(&self, shown: &Elsewhere, cx: &App) -> SharedString {
        let is_it = |computer| shown.target == Target::Computer(computer);
        match self.computers.read(cx).moving().filter(|moving| is_it(moving.computer)) {
            Some(moving) if moving.way == Way::Here => "Moving to this phone…".into(),
            Some(_) => format!("Moving to {}…", shown.name).into(),
            None if shown.is_connecting => format!("Connecting to {} again…", shown.name).into(),
            None if shown.playback.phase == Phase::Ad => format!("Ad on {}", shown.name).into(),
            None if self.is_playing(shown, cx) => format!("Playing on {}", shown.name).into(),
            None => format!("Paused on {}", shown.name).into(),
        }
    }

    fn is_moving(&self, cx: &App) -> bool {
        self.computers.read(cx).moving().is_some()
    }

    fn play_button(&self, shown: &Elsewhere, id: &'static str, size: f32, cx: &Context<Self>) -> Stateful<Div> {
        let theme = cx.global::<Theme>();
        let is_playing = self.is_playing(shown, cx);
        let (icon, label) = if is_playing { (Icon::Pause, "Pause") } else { (Icon::Play, "Play") };
        round(id, icon, label, size, size * 0.6, theme).on_click(cx.listener(move |this, _, _, cx| {
            this.tell(if is_playing { Command::Pause } else { Command::Play }, cx);
        }))
    }

    fn here_button(&self, id: &'static str, cx: &Context<Self>) -> Stateful<Div> {
        let theme = cx.global::<Theme>();
        let is_moving = self.is_moving(cx);
        div()
            .id(id)
            .role(Role::Button)
            .aria_label("Play here")
            .occlude()
            .flex_none()
            .tall(36.0)
            .px(px(14.0))
            .flex()
            .items_center()
            .rounded_full()
            .bg(theme.inverse)
            .text_color(theme.inverse_text)
            .text_size(px(14.0))
            .font_weight(FontWeight::MEDIUM)
            .lights_up_in(theme.inverse_text)
            .when(is_moving, |button| button.opacity(OFF))
            .when(!is_moving, |button| button.on_click(cx.listener(|this, _, _, cx| this.bring_here(cx))))
            .child("Play here")
    }

    fn queue_button(&self, shown: &Elsewhere, cx: &Context<Self>) -> Option<Stateful<Div>> {
        let (theme, target) = (cx.global::<Theme>(), shown.target);
        let button = chip("remote-queue", "Queue", theme)
            .on_click(cx.listener(move |_, _, _, cx| cx.emit(RemoteEvent::Queue(target))));
        (!shown.queue.videos.is_empty()).then_some(button)
    }

    fn render_line(&self, shown: &Elsewhere, cx: &Context<Self>) -> impl IntoElement + use<> {
        let theme = cx.global::<Theme>();
        let (width, height) = PICTURE_SIZE;
        let words = div()
            .flex_1()
            .min_w_0()
            .child(
                div()
                    .truncate()
                    .text_size(px(14.0))
                    .line_height(px(20.0))
                    .font_weight(FontWeight::MEDIUM)
                    .map(|line| fill_title(line, shown, theme)),
            )
            .child(
                div()
                    .truncate()
                    .text_size(px(12.0))
                    .line_height(px(16.0))
                    .text_color(theme.text_secondary)
                    .child(self.where_it_is(shown, cx)),
            );
        // Whoever controls it wants to pause it. An offer can only be taken or sent away.
        let is_controlled = shown.is_chosen && shown.playback.phase.is_active();
        let last = if is_controlled {
            self.play_button(shown, "remote-line-play", BUTTON, cx)
        } else {
            round("remote-dismiss", Icon::Close, if is_tv(shown) { "Disconnect" } else { "Hide" }, BUTTON, 24.0, theme)
                .on_click(cx.listener(|this, _, _, cx| this.dismiss(cx)))
        };
        let progress = self.share(shown, cx).map(|share| {
            // Between the round corners.
            let way = div().absolute().left(px(RADIUS)).right(px(RADIUS)).bottom_0().h(px(PROGRESS));
            way.child(div().h_full().w(relative(share)).bg(rgb(BRAND)))
        });
        div()
            .id("remote-line")
            .role(Role::Button)
            .aria_label("Show the remote control")
            .size_full()
            .occlude()
            .overflow_hidden()
            .rounded(px(RADIUS))
            .border_1()
            .border_color(theme.outline)
            .bg(theme.menu)
            .pl(px(MARGIN))
            .flex()
            .items_center()
            .gap(px(10.0))
            .ripples(theme)
            .on_click(cx.listener(|this, _, _, cx| {
                this.panel.open(cx);
                cx.notify();
            }))
            // Large letters need its room.
            .when(!are_large(), |line| line.child(picture(shown.picture.clone(), width, height, 6.0, theme)))
            .child(words)
            .child(self.here_button("remote-line-here", cx))
            .child(last)
            .children(progress)
    }

    // For a TV that is there and plays nothing, or that is only being opened.
    fn render_idle(&self, tv: &IdleTv, cx: &Context<Self>) -> Stateful<Div> {
        let theme = cx.global::<Theme>();
        let (title, line) = match tv.is_connecting {
            true => (format!("Connecting to {}…", tv.name), "This can take a moment"),
            false => (format!("Connected to {}", tv.name), "Hold a video to play it there"),
        };
        let words = div()
            .flex_1()
            .min_w_0()
            .child(
                div().truncate().text_size(px(14.0)).line_height(px(20.0)).font_weight(FontWeight::MEDIUM).child(title),
            )
            .child(
                div().truncate().text_size(px(12.0)).line_height(px(16.0)).text_color(theme.text_secondary).child(line),
            );
        let close = round("tv-disconnect", Icon::Close, "Disconnect", BUTTON, 24.0, theme)
            .on_click(cx.listener(|this, _, _, cx| this.computers.update(cx, |computers, cx| computers.leave_tv(cx))));
        div()
            .id("idle-tv")
            .size_full()
            .occlude()
            .overflow_hidden()
            .rounded(px(RADIUS))
            .border_1()
            .border_color(theme.outline)
            .bg(theme.menu)
            .pl(px(SIDE))
            .flex()
            .items_center()
            .gap(px(SIDE))
            .child(Icon::Devices.view(24.0, theme.text))
            .child(words)
            .child(close)
    }

    fn on_slide(&mut self, slider: Slider, pull: Pull, left: Pixels, width: Pixels, cx: &mut Context<Self>) {
        let width = width.max(px(1.0));
        let at = |x: Pixels| ((x - left) / width).clamp(0.0, 1.0);
        let (share, is_over) = match pull {
            Pull::Start(place) => {
                self.held = at(place.x);
                return;
            }
            Pull::Move(way) => ((self.held + way.x / width).clamp(0.0, 1.0), false),
            Pull::End { way, .. } => ((self.held + way.x / width).clamp(0.0, 1.0), true),
            Pull::Tap(place) => (at(place.x), true),
            Pull::Down | Pull::Lost => return,
        };
        match slider {
            Slider::Place => {
                self.sought = (!is_over).then_some(share);
                let playback = self.shown.as_ref().map(|shown| shown.playback.clone());
                if is_over && let Some(Playback { video, length: Some(length), .. }) = playback {
                    self.tell(Command::Seek { video: video.id, position: length.mul_f32(share) }, cx);
                }
            }
            Slider::Volume => {
                self.turned = (!is_over).then_some(share);
                #[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "it's 0 to 100")]
                let percent = (share * LOUDEST).round() as u8;
                self.tell(Command::Volume { percent }, cx);
            }
        }
        cx.notify();
    }

    fn render_slider(&self, slider: Slider, share: f32, left: Pixels, width: Pixels, cx: &Context<Self>) -> Div {
        let theme = cx.global::<Theme>();
        let (finger, color) = match slider {
            Slider::Place => (&self.seeker, rgb(BRAND)),
            Slider::Volume => (&self.volume, theme.text),
        };
        let this = cx.weak_entity();
        let track = || div().absolute().left_0().top(px((REACH - TRACK) / 2.0)).h(px(TRACK)).rounded_full();
        let knob = div().absolute().top(px((REACH - KNOB) / 2.0)).left(width * share - px(KNOB / 2.0));
        div()
            .relative()
            .flex_none()
            .w(width)
            .h(px(REACH))
            .child(track().w_full().bg(theme.outline))
            .child(track().w(width * share).bg(color))
            .child(knob.size(px(KNOB)).rounded_full().bg(color))
            .child(finger.area(move |pull, _, cx| {
                let _ = this.update(cx, |this, cx| this.on_slide(slider, pull, left, width, cx));
            }))
    }

    fn render_large(&self, shown: &Elsewhere, window: &Window, cx: &Context<Self>) -> AnyElement {
        let theme = cx.global::<Theme>();
        let (safe, space) = (window.insets().safe_area, window.viewport_size());
        let width = (space.width - safe.left - safe.right - px(2.0 * SIDE)).min(px(WIDEST));
        let left = (space.width - width) / 2.0;
        // On its side, a phone has less room for the picture than it's wide.
        let high = (width * 9.0 / 16.0).min(space.height * 0.35);
        let from = shown.playback.video.id;
        let is_live = shown.playback.length.is_none();
        let step = |id, icon, label, command: Command| {
            round(id, icon, label, 56.0, 32.0, theme)
                .on_click(cx.listener(move |this, _, _, cx| this.tell(command.clone(), cx)))
        };
        let is_in_ad = shown.playback.phase == Phase::Ad && is_tv(shown);
        let times = shown.playback.length.filter(|_| !is_live && !is_in_ad).map(|length| {
            let now = self.sought.map_or_else(|| self.position(shown, cx), |share| length.mul_f32(share));
            div()
                .flex()
                .justify_between()
                .text_size(px(12.0))
                .text_color(theme.text_secondary)
                .child(clock(now.as_secs_f64()))
                .child(clock(length.as_secs_f64()))
        });
        let place = self.share(shown, cx).map(|share| self.render_slider(Slider::Place, share, left, width, cx));
        let volume = shown.has_volume.then(|| {
            let icon = px(40.0);
            let slider = self.render_slider(Slider::Volume, self.loudness(shown, cx), left + icon, width - icon, cx);
            div()
                .flex()
                .items_center()
                .child(div().flex_none().w(icon).child(Icon::VolumeHigh.view(24.0, theme.text)))
                .child(slider)
        });
        let skip = shown.can_skip_ad.then(|| {
            chip("remote-skip", "Skip ad", theme)
                .on_click(cx.listener(|this, _, _, cx| this.computers.read(cx).skip_ad_on_tv()))
        });
        let leave = is_tv(shown).then(|| {
            chip("remote-disconnect", "Disconnect", theme).on_click(cx.listener(|this, _, _, cx| this.dismiss(cx)))
        });
        div()
            .id("remote-page")
            .size_full()
            .flex()
            .flex_col()
            .items_center()
            .overflow_y_scroll()
            .restrict_scroll_to_axis()
            .track_scroll(&self.scroll)
            .pb(safe.bottom + px(SIDE))
            .child(
                // What a finger does is at the lower end, near the thumb. Large letters need more than the page, which
                // scrolls then.
                div()
                    .flex_none()
                    .w(width)
                    .min_h(relative(1.0))
                    .flex()
                    .flex_col()
                    .justify_between()
                    .gap(px(24.0))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(12.0))
                            .child(picture(shown.picture.clone(), f32::from(width), f32::from(high), RADIUS, theme))
                            .child(
                                div()
                                    .line_clamp(2)
                                    .text_size(px(18.0))
                                    .line_height(px(24.0))
                                    .font_weight(FontWeight::BOLD)
                                    .map(|line| fill_title(line, shown, theme)),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(16.0))
                            .child(div().children(place).children(times))
                            .children(skip.map(|skip| div().flex().justify_center().child(skip)))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .gap(px(24.0))
                                    .child(step(
                                        "remote-previous",
                                        Icon::Previous,
                                        "Previous video",
                                        Command::Previous { from },
                                    ))
                                    .child(self.play_button(shown, "remote-play", PLAY, cx).bg(theme.chip))
                                    .child(step("remote-next", Icon::Next, "Next video", Command::Next { from })),
                            )
                            .children(volume)
                            .child(
                                div()
                                    .flex()
                                    .flex_wrap()
                                    .justify_center()
                                    .gap(px(12.0))
                                    .children(self.queue_button(shown, cx))
                                    .children(leave)
                                    .child(self.here_button("remote-here", cx)),
                            ),
                    ),
            )
            .into_any_element()
    }
}

fn is_tv(shown: &Elsewhere) -> bool {
    matches!(shown.target, Target::Tv(_))
}

fn chip(id: &'static str, label: &'static str, theme: &Theme) -> Stateful<Div> {
    div()
        .id(id)
        .role(Role::Button)
        .aria_label(label)
        .occlude()
        .flex_none()
        .tall(36.0)
        .px(px(14.0))
        .flex()
        .items_center()
        .rounded_full()
        .bg(theme.chip)
        .text_size(px(14.0))
        .font_weight(FontWeight::MEDIUM)
        .lights_up(theme)
        .child(label)
}

fn line_height() -> f32 {
    grown_row(LINE, 2.0 * MARGIN, &[(14.0, 20.0), (12.0, 16.0)])
}

// A grey bar stands for a title that YouTube hasn't said yet.
fn fill_title(line: Div, shown: &Elsewhere, theme: &Theme) -> Div {
    match &shown.title {
        Some(title) => line.child(title.clone()),
        None => line.py(px(4.0)).child(waiting_bar(0.6, theme)),
    }
}

fn picture(picture: Option<ImageSource>, width: f32, height: f32, radius: f32, theme: &Theme) -> Div {
    let place = div().flex_none().w(px(width)).h(px(height)).overflow_hidden().rounded(px(radius)).bg(theme.chip);
    place.children(picture.map(|picture| {
        img(picture)
            .id("remote-picture")
            .size_full()
            .aspect_ratio(width / height)
            .rounded(px(radius))
            .object_fit(ObjectFit::Cover)
            .fade_in(PICTURE)
    }))
}

fn round(id: &'static str, icon: Icon, label: &'static str, size: f32, icon_size: f32, theme: &Theme) -> Stateful<Div> {
    div()
        .id(id)
        .role(Role::Button)
        .aria_label(label)
        .occlude()
        .flex_none()
        .size(px(size))
        .flex()
        .items_center()
        .justify_center()
        .rounded_full()
        .lights_up(theme)
        .child(icon.view(icon_size, theme.text))
}

impl Render for RemotePlayer {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let layer = div().absolute().inset_0();
        let shown = self.shown.clone();
        if shown.is_none() && self.idle.is_none() {
            return layer;
        }
        let up = self.place.follow(window).clamp(0.0, 1.0);
        let line = (self.is_there || up > OUT).then(|| {
            let shift = point(px(0.0), px(line_height() + MARGIN) * (1.0 - up));
            let by = Move { shift, opacity: self.place.solid(), ..Move::default() };
            div()
                .absolute()
                .left(rail(window) + margin(READ, window) + px(MARGIN))
                .right(margin(READ, window) + px(MARGIN))
                .bottom(bar_height(window) + px(MARGIN))
                .h(px(line_height()))
                .children(match (&self.idle, &shown) {
                    (Some(tv), _) => Some(unread(moved(self.render_idle(tv, cx), by), self.panel.is_open())),
                    (None, Some(shown)) => Some(unread(moved(self.render_line(shown, cx), by), self.panel.is_open())),
                    (None, None) => None,
                })
        });
        let large = shown.filter(|_| self.panel.is_there()).and_then(|shown| {
            let body = self.render_large(&shown, window, cx);
            let name = self.where_it_is(&shown, cx);
            self.panel.view(name, body, is_up(&self.scroll), |this: &mut Self| &mut this.panel, window, cx)
        });
        layer
            .children(line)
            .children(large.map(|large| div().absolute().inset_0().top(window.insets().safe_area.top).child(large)))
    }
}

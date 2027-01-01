use std::time::{Duration, Instant};

use ferristube_backend::{Word, word};
use ferristube_link::{Command, Phase, Playback};
use ferristube_streamer::Cover;
use gpui::prelude::*;
use gpui::{
    AnyElement, Context, Direction, Div, ElementId, Empty, Entity, ImageSource, ObjectFit, SharedString, Stateful,
    Subscription, Task, Window, div, img, px, relative,
};

use super::{Devices, Elsewhere, Target};
use crate::buttons::{pill, plain, round, strong};
use crate::cards::spinner;
use crate::icons::Icon;
use crate::player::clock;
use crate::slider::{Slide, slide_area};
use crate::streamer::{TITLE_HIDDEN, covers};
use crate::theme::Theme;
use crate::tooltip::tooltip;

const BAR: f32 = 72.0;
const PICTURE: f32 = 48.0;
const KNOB: f32 = 12.0;
const VOLUME: f32 = 88.0;
const VOLUME_FROM: f32 = 1000.0;
const TIME_FROM: f32 = 760.0;
const WORDS_FROM: f32 = 900.0;
const TICK: Duration = Duration::from_millis(250);
// How long the bar shows what the person did before the other device says so itself.
const PATIENCE: Duration = Duration::from_secs(2);

#[derive(Clone, Copy, PartialEq, Eq)]
enum Line {
    Position,
    Volume,
}

struct Wanted {
    line: Line,
    at: f32,
    // None while it's still dragged.
    since: Option<Instant>,
}

// Along the lower edge of the window, for a video that another device plays.
pub struct DeviceBar {
    devices: Entity<Devices>,
    has_own_video: bool,
    wanted: Option<Wanted>,
    // The second that is on the screen.
    shown: u64,
    ticker: Option<Task<()>>,
    _subscription: Subscription,
}

impl DeviceBar {
    pub fn new(cx: &mut Context<Self>) -> Self {
        let devices = Devices::of(cx);
        let subscription = cx.observe(&devices, |this, _, cx| {
            this.wanted.take_if(|wanted| wanted.since.is_some());
            cx.notify();
        });
        Self { devices, has_own_video: false, wanted: None, shown: 0, ticker: None, _subscription: subscription }
    }

    // How tall it is now.
    pub fn fit(&mut self, has_own_video: bool, cx: &mut Context<Self>) -> f32 {
        self.has_own_video = has_own_video;
        if self.devices.read(cx).on_bar(has_own_video).is_some() { BAR } else { 0.0 }
    }

    fn elsewhere(&self, cx: &Context<Self>) -> Option<Elsewhere> {
        self.devices.read(cx).on_bar(self.has_own_video)
    }

    fn device(&self, cx: &Context<Self>) -> Option<(Target, Playback)> {
        let elsewhere = self.elsewhere(cx)?;
        Some((elsewhere.target, elsewhere.playback?))
    }

    fn wanted(&self, line: Line) -> Option<f32> {
        let wanted = self.wanted.as_ref().filter(|wanted| wanted.line == line)?;
        wanted.since.is_none_or(|since| since.elapsed() < PATIENCE).then_some(wanted.at)
    }

    fn is_dragged(&self, line: Line) -> bool {
        self.wanted.as_ref().is_some_and(|wanted| wanted.line == line && wanted.since.is_none())
    }

    // Redraws once a second, and only while the other device plays.
    fn follow(&mut self, playback: &Playback, cx: &mut Context<Self>) {
        self.shown = playback.position_now().as_secs();
        if playback.phase != Phase::Playing || self.ticker.is_some() {
            return;
        }
        self.ticker = Some(cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(TICK).await;
                let goes_on = this.update(cx, |this, cx| {
                    let playing = this.device(cx).filter(|(_, playback)| playback.phase == Phase::Playing);
                    let Some((_, playback)) = playing else {
                        this.ticker = None;
                        return false;
                    };
                    if playback.position_now().as_secs() != this.shown {
                        cx.notify();
                    }
                    true
                });
                if !goes_on.unwrap_or(false) {
                    break;
                }
            }
        }));
    }

    fn command(&self, device: Target, command: Command, cx: &mut Context<Self>) {
        self.devices.update(cx, |devices, cx| devices.command(device, command, cx));
    }

    fn on_slide(&mut self, line: Line, slide: Slide, cx: &mut Context<Self>) {
        let (at, is_over) = match slide {
            Slide::Hover(_) | Slide::Leave => return,
            Slide::Start(at) | Slide::Move(at) => (at, false),
            Slide::End(at) => (at, true),
        };
        self.wanted = Some(Wanted { line, at, since: is_over.then(Instant::now) });
        cx.notify();
        let Some((device, playback)) = self.device(cx) else { return };
        match (line, playback.length) {
            (Line::Volume, _) => {
                self.command(device, Command::Volume { percent: (at * 100.0).round() as u8 }, cx);
            }
            (Line::Position, Some(length)) if is_over => {
                let position = length.mul_f32(at);
                self.command(device, Command::Seek { video: playback.video.id, position }, cx);
            }
            _ => {}
        }
    }

    fn render_line(&self, id: &'static str, line: Line, at: f32, theme: &Theme, cx: &Context<Self>) -> Stateful<Div> {
        let this = cx.weak_entity();
        let at = self.wanted(line).unwrap_or(at).clamp(0.0, 1.0);
        div()
            .id(id)
            .relative()
            .h(px(32.0))
            .flex()
            .items_center()
            .cursor_pointer()
            .child(
                div()
                    .w_full()
                    .h(px(4.0))
                    .rounded_full()
                    .bg(theme.chip_hover)
                    .child(div().h_full().w(relative(at)).rounded_full().bg(theme.text)),
            )
            .child(div().absolute().left(relative(at)).ml(px(-KNOB / 2.0)).size(px(KNOB)).rounded_full().bg(theme.text))
            .child(slide_area(self.is_dragged(line), false, move |slide, _, cx| {
                let _ = this.update(cx, |this, cx| this.on_slide(line, slide, cx));
            }))
    }

    // Nothing plays there, or not yet.
    fn render_waiting(&self, elsewhere: &Elsewhere, theme: &Theme, cx: &Context<Self>) -> AnyElement {
        let name = self.devices.read(cx).name_of(elsewhere.target, cx);
        let (icon, title, line) = match elsewhere.is_connecting {
            true => (spinner(theme).into_any_element(), format!("Connecting to {name}"), "This can take a moment."),
            false => (
                Icon::DevicesFilled.view(24.0, theme.text).into_any_element(),
                format!("Connected to {name}"),
                "Right-click a video to play it there.",
            ),
        };
        let id = elsewhere.target;
        let label = if elsewhere.is_connecting { word(Word::Cancel, cx) } else { "Disconnect".into() };
        let close = quiet("close-device-bar", Icon::Close, label, theme).on_click(
            cx.listener(move |this, _, _, cx| this.devices.update(cx, |devices, cx| devices.dismiss(id, cx))),
        );
        bar(theme)
            .child(icon)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(div().truncate().child(title))
                    .child(div().truncate().text_size(px(12.0)).text_color(theme.text_secondary).child(line)),
            )
            .child(close)
            .into_any_element()
    }

    fn render_position(
        &self,
        elsewhere: &Elsewhere,
        playback: &Playback,
        width: f32,
        theme: &Theme,
        cx: &Context<Self>,
    ) -> Div {
        let row = div().flex_1().min_w_0().flex().items_center().gap_3();
        let says = |text: &'static str| {
            let (text_color, back) = (theme.text, theme.chip);
            div().px_2().rounded(px(4.0)).bg(back).text_color(text_color).text_size(px(12.0)).child(text)
        };
        let length = match (playback.phase, playback.length) {
            (Phase::Ad, _) => {
                let skip = elsewhere.can_skip_ad.then(|| {
                    pill("skip-ad-there", theme)
                        .child("Skip ad")
                        .on_click(cx.listener(|this, _, _, cx| this.devices.read(cx).skip_ad_on_tv()))
                });
                return row.child(says("Ad")).children(skip);
            }
            (Phase::Failed, _) => return row,
            (Phase::Buffering, None) => return row,
            (_, None) => return row.child(says("Live")),
            (_, Some(length)) => length.as_secs_f64(),
        };
        let now = playback.position_now().as_secs_f64();
        let at = if length > 0.0 { (now / length) as f32 } else { 0.0 };
        let shown = self.wanted(Line::Position).map_or(now, |at| f64::from(at) * length);
        let time = |seconds: f64| {
            (width >= TIME_FROM)
                .then(|| div().flex_none().text_size(px(12.0)).text_color(theme.text_secondary).child(clock(seconds)))
        };
        row.children(time(shown))
            .child(self.render_line("device-position", Line::Position, at, theme, cx).flex_1())
            .children(time(length))
    }
}

impl Render for DeviceBar {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(elsewhere) = self.elsewhere(cx) else { return Empty.into_any_element() };
        let id = elsewhere.target;
        let Some(playback) = elsewhere.playback.clone() else {
            return self.render_waiting(&elsewhere, cx.global::<Theme>(), cx);
        };
        self.follow(&playback, cx);
        let width = f32::from(window.viewport_size().width);
        let theme = cx.global::<Theme>();
        let devices = self.devices.read(cx);
        let (known, picture) = devices.shown(&playback, cx).unzip();
        let name = devices.name_of(id, cx);
        let (title, line) = match playback.phase {
            Phase::Failed => (
                format!("{name} can't play this video").into(),
                "If it's private, the account there needs access to it.".into(),
            ),
            _ => (
                match known {
                    Some(title) => title,
                    None if covers(Cover::Titles, cx) => TITLE_HIDDEN.into(),
                    None if playback.download.is_some() => "A download".into(),
                    None => SharedString::default(),
                },
                match elsewhere.is_connecting {
                    true => format!("Connecting to {name} again").into(),
                    false => SharedString::from(format!("Playing on {name}")),
                },
            ),
        };
        let picture = picture.flatten();
        let is_playing = playback.phase.is_active();
        let video = playback.video.id;
        let play = match is_playing {
            true => round("device-pause", Icon::Pause, "Pause", theme)
                .on_click(cx.listener(move |this, _, _, cx| this.command(id, Command::Pause, cx))),
            false => round("device-play", Icon::Play, "Play", theme)
                .on_click(cx.listener(move |this, _, _, cx| this.command(id, Command::Play, cx))),
        };
        let next = round("device-next", Icon::Next, "Next", theme)
            .on_click(cx.listener(move |this, _, _, cx| this.command(id, Command::Next { from: video }, cx)));
        let is_silent = playback.is_muted || playback.volume == 0;
        let volume = (width >= VOLUME_FROM && elsewhere.has_volume).then(|| {
            let icon = match playback.volume {
                _ if is_silent => Icon::VolumeOff,
                51.. => Icon::VolumeHigh,
                _ => Icon::VolumeLow,
            };
            let (label, loudness) =
                if is_silent { ("Unmute", 0.0) } else { ("Mute", f32::from(playback.volume) / 100.0) };
            let mute = Command::Mute { is_muted: !is_silent };
            div()
                .flex()
                .flex_none()
                .items_center()
                .gap_2()
                .child(
                    quiet("device-mute", icon, label.into(), theme)
                        .on_click(cx.listener(move |this, _, _, cx| this.command(id, mute.clone(), cx))),
                )
                .child(self.render_line("device-volume", Line::Volume, loudness, theme, cx).w(px(VOLUME)))
        });
        let here = strong("play-here", theme).child("Play here").on_click(cx.listener(move |this, _, _, cx| {
            this.devices.update(cx, |devices, cx| devices.take_over(id, cx));
        }));
        let label = match id {
            Target::Tv(_) => "Disconnect. The TV plays on.".into(),
            _ => word(Word::Close, cx),
        };
        let close = quiet("close-device-bar", Icon::Close, label, theme).on_click(
            cx.listener(move |this, _, _, cx| this.devices.update(cx, |devices, cx| devices.dismiss(id, cx))),
        );
        bar(theme)
            .child(render_picture(picture, theme))
            .child(
                div()
                    .w(relative(if width >= WORDS_FROM { 0.22 } else { 0.28 }))
                    .flex_none()
                    .min_w_0()
                    .child(div().truncate().child(title))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_1()
                            .text_size(px(12.0))
                            .text_color(theme.text_secondary)
                            .child(Icon::Devices.view(16.0, theme.text_secondary))
                            .child(div().min_w_0().truncate().child(line)),
                    ),
            )
            .child(play)
            .child(next)
            .child(self.render_position(&elsewhere, &playback, width, theme, cx))
            .children(volume)
            .child(here)
            .child(close)
            .into_any_element()
    }
}

fn bar(theme: &Theme) -> Stateful<Div> {
    div()
        .id("device-bar")
        // It is a player's controls.
        .direction(Direction::LeftToRight)
        .occlude()
        // The keys go on working for the player here.
        .capture_any_mouse_down(|_, window, _| window.prevent_default())
        .flex_none()
        .h(px(BAR))
        .px_4()
        .flex()
        .items_center()
        .gap_3()
        .border_t_1()
        .border_color(theme.outline)
        .bg(theme.page())
        .text_size(px(14.0))
        .line_height(px(20.0))
}

fn render_picture(picture: Option<ImageSource>, theme: &Theme) -> AnyElement {
    div()
        .flex_none()
        .w(px(PICTURE * 16.0 / 9.0))
        .h(px(PICTURE))
        .rounded(px(6.0))
        .overflow_hidden()
        .bg(theme.chip)
        .children(picture.map(|picture| img(picture).size_full().rounded(px(6.0)).object_fit(ObjectFit::Cover)))
        .into_any_element()
}

fn quiet(id: impl Into<ElementId>, icon: Icon, label: SharedString, theme: &Theme) -> Stateful<Div> {
    plain(id, theme).px_2().aria_label(label.clone()).tooltip(tooltip(label)).child(icon.view(24.0, theme.text))
}

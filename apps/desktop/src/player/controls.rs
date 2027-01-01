use std::time::Duration;

use ferristube_backend::{Word, word};
use ferristube_player::{Phase, Status};
use ferristube_ui::captions::Captioned;
pub use ferristube_ui::clock;
use gpui::prelude::*;
use gpui::{
    Animation, AnimationExt, AnyElement, App, Context, Div, FontWeight, HoverListenerMode, MouseButton, Role, Stateful,
    Transformation, Window, div, percentage, px, rgb,
};

use super::control_row::{Row, Tool};
use super::layout::Layout;
use super::menu::Menu;
use super::theater::is_theater;
use super::view::{PlayerEvent, PlayerView};
use crate::icons::Icon;
use crate::key_hint::KeyHint;
use crate::settings::Settings;
use crate::shortcuts::Shortcut;
use crate::theme::{BRAND, black, white};
use crate::tooltip::tooltip;

const SPINNER: f32 = 64.0;
const UNDER_SPINNER: f32 = 8.0;
const SPINNER_DELAY: Duration = Duration::from_millis(400);
const AUTOPLAY_WIDTH: f32 = 30.0;
const AUTOPLAY_KNOB: f32 = 14.0;
// In the small player, where the ad's card ends before the play button in the middle.
const MINI_CARD: f32 = 190.0;
const MIN_CARD: f32 = 88.0;
const MINI_PLAY: f32 = 50.0;
// The label and the button to skip the ad need a row each in a player that is narrower than this.
const ONE_ROW_FROM: f32 = 250.0;
const ROW: f32 = 28.0;
pub const GAP: f32 = 8.0;
pub const BEFORE_VOLUME: f32 = 4.0;
pub const PILL_SIDE: f32 = 4.0;
const UNAVAILABLE: f32 = 0.3;
const LINE: f32 = 3.0;

impl PlayerView {
    pub(super) fn render_controls(
        &self,
        status: &Status,
        layout: &Layout,
        window: &Window,
        cx: &Context<Self>,
    ) -> Option<AnyElement> {
        let opacity = self.controls.value() * self.uncovered();
        if opacity == 0.0 {
            return None;
        }
        let (play_icon, play_label) = self.play_look(status);
        let row = self.fit_row(status, layout, window, cx);
        let layout = &row.layout;
        let play = pill("play-group", layout).child(
            button("play", play_icon, play_label, layout)
                .on_click(cx.listener(|this, _, _, cx| this.toggle_playing(cx))),
        );
        let left = div()
            .id("left-controls")
            .flex()
            .flex_none()
            .items_center()
            .gap(px(GAP))
            .hover_listener_mode(HoverListenerMode::InputModalityIndependent)
            .on_hover(cx.listener(Self::on_left_controls_hover))
            .child(play)
            .when(!self.is_ad() && !layout.is_narrow, |left| left.child(self.render_neighbours(layout, cx)))
            .child(div().ml(px(BEFORE_VOLUME)).child(self.render_player_volume(layout, cx)))
            // A narrow player has room for either the volume slider or the time.
            .when(row.has_both || self.volume_panel.width.value() == 0.0, |left| {
                left.child(if self.is_live() {
                    self.render_live_badge(status, layout, cx)
                } else {
                    self.render_time(status, layout, cx).into_any_element()
                })
            });
        let has_strip = self.progress.fine.shown.value() > 0.0;
        let strip = has_strip.then(|| self.render_strip(self.shown_position(status), layout, cx)).flatten();

        let controls = div()
            .id("controls")
            .absolute()
            .bottom(px(self.cover_height()))
            .left_0()
            .right_0()
            .px(px(layout.side))
            .opacity(opacity)
            .when(self.has_progress_bar(), |controls| controls.child(self.render_progress(status, layout, window, cx)))
            .children(strip)
            .when(!has_strip, |controls| {
                controls.child(
                    div()
                        // Clicks between the buttons don't pause the video, and holding one isn't a hold on the video.
                        .id("control-row")
                        .on_click(|_, _, cx| cx.stop_propagation())
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|this, _, window, cx| {
                                window.focus(&this.focus, cx);
                                cx.stop_propagation();
                            }),
                        )
                        .flex()
                        .items_center()
                        .justify_between()
                        .h(px(layout.bar))
                        .text_size(px(layout.text))
                        .font_weight(FontWeight::MEDIUM)
                        .child(left)
                        .child(self.render_right_controls(&row, window, cx)),
                )
            });
        Some(controls.into_any_element())
    }

    pub(super) fn play_look(&self, status: &Status) -> (Icon, KeyHint) {
        match status.phase {
            _ if self.is_playing() => (Icon::Pause, ("Pause", Shortcut::PlayPause).into()),
            Phase::Ended => (Icon::Replay, "Replay".into()),
            _ => (Icon::Play, ("Play", Shortcut::PlayPause).into()),
        }
    }

    fn render_neighbours(&self, layout: &Layout, cx: &Context<Self>) -> impl IntoElement + use<> {
        pill("neighbours", layout)
            .when(self.has_previous, |pill| {
                pill.child(
                    wide_button("previous", Icon::Previous, ("Previous", Shortcut::PreviousVideo), layout)
                        .on_click(cx.listener(|_, _, _, cx| cx.emit(PlayerEvent::Previous))),
                )
            })
            .child(
                wide_button("next", Icon::Next, ("Next", Shortcut::NextVideo), layout)
                    .on_click(cx.listener(|_, _, _, cx| cx.emit(PlayerEvent::Next))),
            )
    }

    fn render_time(&self, status: &Status, layout: &Layout, cx: &Context<Self>) -> impl IntoElement + use<> {
        let (time, left) = self.time_text(status, layout, cx);
        pill("time", layout)
            .px_1()
            .cursor_pointer()
            .child(
                div()
                    .h(px(layout.pill - 8.0))
                    .px_3()
                    .flex()
                    .items_center()
                    .rounded_full()
                    .group_hover("time", |style| style.bg(white(0.1)))
                    .whitespace_nowrap()
                    .child(time)
                    .children(left.map(|left| div().ml_2().text_color(white(0.7)).child(left))),
            )
            .on_click(cx.listener(|this, _, _, cx| {
                this.shows_time_left = !this.shows_time_left;
                cx.notify();
            }))
    }

    // And what is left at the speed it plays at, if that shows too.
    pub(super) fn time_text(&self, status: &Status, layout: &Layout, cx: &App) -> (String, Option<String>) {
        let (position, duration) = (self.shown_position(status), self.duration());
        // Whole seconds of both, so that it adds up to the time that is shown beside it.
        let seconds_left = (duration.floor() - position.floor()).max(0.0);
        let time = if self.shows_time_left {
            format!("-{} / {}", clock(seconds_left), clock(duration))
        } else {
            format!("{} / {}", clock(position), clock(duration))
        };
        let left = if status.phase == Phase::Ended { None } else { self.time_left(seconds_left, layout, cx) };
        (time, left)
    }

    // Of the video as it plays, which takes less than its length when it plays faster.
    fn time_left(&self, seconds: f64, layout: &Layout, cx: &App) -> Option<String> {
        if self.is_ad() || layout.is_narrow || !cx.global::<Settings>().playback.shows_time_left {
            return None;
        }
        let left = clock((seconds / self.speed).ceil());
        Some(if self.speed == 1.0 { format!("{left} left") } else { format!("{left} left at {}x", self.speed) })
    }

    fn render_right_controls(&self, row: &Row, window: &Window, cx: &Context<Self>) -> impl IntoElement + use<> {
        let layout = &row.layout;
        let is_fullscreen = window.is_fullscreen();
        let buttons = row.tools.iter().filter_map(|tool| {
            Some(match tool {
                Tool::Autoplay => self.render_autoplay(layout, cx).into_any_element(),
                Tool::Captions => self.render_captions_button(layout, cx).into_any_element(),
                Tool::Devices => self.render_devices_button(layout, cx)?.into_any_element(),
                Tool::Extensions => self.render_extensions_button(layout, cx)?.into_any_element(),
                Tool::Screenshot => {
                    let label = ("Take a screenshot", Shortcut::Screenshot);
                    wide_button("screenshot", Icon::Screenshot, label, layout)
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.menu = None;
                            this.take_screenshot(cx);
                        }))
                        .into_any_element()
                }
                Tool::Settings => wide_button("settings", Icon::Settings, word(Word::Settings, cx), layout)
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.menu = match this.menu {
                            None | Some(Menu::Devices | Menu::Extensions) => Some(Menu::Main),
                            _ => None,
                        };
                        cx.notify();
                    }))
                    .into_any_element(),
                Tool::PictureInPicture => {
                    let label = ("Picture in picture", Shortcut::PictureInPicture);
                    wide_button("pip", Icon::PictureInPicture, label, layout)
                        .on_click(cx.listener(|_, _, _, cx| cx.emit(PlayerEvent::PictureInPicture)))
                        .into_any_element()
                }
                Tool::Theater => {
                    let label = if is_theater(cx) { "Default view" } else { "Theater mode" };
                    wide_button("theater", Icon::Theater, (label, Shortcut::Theater), layout)
                        .on_click(cx.listener(|_, _, _, cx| cx.emit(PlayerEvent::TheaterToggled)))
                        .into_any_element()
                }
                Tool::Fullscreen => {
                    let (icon, label) = match is_fullscreen {
                        true => (Icon::FullscreenExit, "Exit full screen"),
                        false => (Icon::Fullscreen, "Full screen"),
                    };
                    wide_button("fullscreen", icon, (label, Shortcut::FullScreen), layout)
                        .on_click(cx.listener(|this, _, window, cx| this.toggle_full_screen(window, cx)))
                        .into_any_element()
                }
            })
        });
        pill("right-controls", layout).px(px(PILL_SIDE)).children(buttons)
    }

    // Red and under the icon while captions are on.
    fn render_captions_button(&self, layout: &Layout, cx: &Context<Self>) -> impl IntoElement + use<> {
        let has_captions = self.has_captions();
        let label: KeyHint = match has_captions {
            true => ("Subtitles/closed captions", Shortcut::Captions).into(),
            false => "Subtitles/closed captions unavailable".into(),
        };
        let width = layout.icon * self.captions.line.value();
        control("captions", label, layout.button, layout)
            .child(Icon::Captions.view(layout.icon, white(if has_captions { 1.0 } else { UNAVAILABLE })))
            .when(!has_captions, Styled::cursor_default)
            .when(width > 0.0, |button| {
                button.child(
                    div()
                        .absolute()
                        .left(px((layout.button - width) / 2.0))
                        .bottom(px((layout.pill - layout.icon) / 2.0 - LINE))
                        .w(px(width))
                        .h(px(LINE))
                        .rounded_full()
                        .bg(rgb(BRAND)),
                )
            })
            .on_click(cx.listener(|this, _, _, cx| this.toggle_captions(cx)))
    }

    fn render_autoplay(&self, layout: &Layout, cx: &Context<Self>) -> impl IntoElement + use<> {
        let is_on = cx.global::<Settings>().autoplay;
        let (label, icon) = if is_on { (Word::AutoplayIsOn, Icon::Play) } else { (Word::AutoplayIsOff, Icon::Pause) };
        let (track, knob, mark) =
            if is_on { (white(1.0), black(0.8), white(1.0)) } else { (white(0.3), white(1.0), black(0.8)) };
        control("autoplay", word(label, cx), layout.button, layout)
            .child(
                div()
                    .w(px(AUTOPLAY_WIDTH))
                    .h(px(AUTOPLAY_KNOB + 4.0))
                    .p(px(2.0))
                    .flex()
                    .rounded_full()
                    .bg(track)
                    .when(is_on, Styled::justify_end)
                    .child(
                        div()
                            .size(px(AUTOPLAY_KNOB))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded_full()
                            .bg(knob)
                            .child(icon.view(10.0, mark)),
                    ),
            )
            .on_click(cx.listener(|this, _, _, cx| {
                let settings = cx.global_mut::<Settings>();
                settings.autoplay = !settings.autoplay;
                this.save_settings(cx);
                cx.notify();
            }))
    }

    pub(super) fn render_ad(&self, layout: &Layout, cx: &Context<Self>) -> Option<AnyElement> {
        let running = self.ads.current.as_ref()?;
        let status = running.screen.as_ref()?.playback.status();
        let left = clock((status.duration - status.position).max(0.0).ceil());
        let label = match self.ads.count {
            0 | 1 => format!("Sponsored • {left}"),
            count => format!("Sponsored {} of {count} • {left}", self.ads.number),
        };
        let ad = &running.ad;
        let is_small = self.is_small();
        let card_room = (layout.width - MINI_PLAY) / 2.0 - layout.side;
        let skip_lift = if is_small && layout.width < ONE_ROW_FROM { ROW } else { 0.0 };
        let card_width = if is_small { card_room.min(MINI_CARD) } else { 420.0 };
        let has_link = ad.click_url.is_some() && card_width >= MIN_CARD;
        let card = div()
            .absolute()
            .left(px(layout.side))
            .bottom(px(layout.bar + 24.0))
            .flex()
            .flex_col()
            .gap_2()
            .items_start()
            .when(has_link, |column| {
                column.child(
                    div()
                        .id("ad-card")
                        .on_click(cx.listener(|this, _, _, cx| {
                            cx.stop_propagation();
                            // There is no room for the button.
                            if this.is_small() {
                                this.visit_advertiser(cx);
                            }
                        }))
                        .when(is_small, Styled::cursor_pointer)
                        .when(self.is_pip(), InteractiveElement::occlude)
                        .flex()
                        .items_center()
                        .gap_4()
                        .p(px(if is_small { 8.0 } else { 12.0 }))
                        .max_w(px(card_width))
                        .rounded(px(12.0))
                        .bg(black(0.7))
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .min_w_0()
                                .children(
                                    ad.title
                                        .clone()
                                        .map(|title| div().truncate().text_size(px(layout.text)).child(title)),
                                )
                                .children(ad.site.clone().map(|site| {
                                    div().truncate().text_size(px(12.0)).text_color(white(0.7)).child(site)
                                })),
                        )
                        .when(!is_small, |card| {
                            card.child(
                                div()
                                    .id("visit-advertiser")
                                    .flex_none()
                                    .flex()
                                    .items_center()
                                    .gap_1()
                                    .h(px(36.0))
                                    .px_4()
                                    .rounded_full()
                                    .bg(white(1.0))
                                    .text_color(rgb(0x0f0f0f))
                                    .text_size(px(14.0))
                                    .cursor_pointer()
                                    .child(ad.button.clone().unwrap_or_else(|| "Visit site".into()))
                                    .child(Icon::External.view(16.0, rgb(0x0f0f0f)))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        cx.stop_propagation();
                                        this.visit_advertiser(cx);
                                    })),
                            )
                        }),
                )
            })
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_1()
                    .text_size(px(if is_small { 12.0 } else { 13.0 }))
                    .child(label)
                    .when(!is_small, |line| {
                        line.child(
                            div()
                                .id("why-this-ad")
                                .tab_index(0)
                                .aria_label("Why this ad?")
                                .tooltip(tooltip("Why this ad?"))
                                .size(px(28.0))
                                .flex()
                                .items_center()
                                .justify_center()
                                .rounded_full()
                                .cursor_pointer()
                                .hover(|style| style.bg(white(0.2)))
                                .focus_visible(|style| style.bg(white(0.2)))
                                .child(Icon::Info.view(18.0, white(1.0)))
                                .on_click(cx.listener(|this, _, _, cx| {
                                    cx.stop_propagation();
                                    this.open_ad_reasons(cx);
                                })),
                        )
                    }),
            );

        let skip = running.seconds_until_skip(status.position).map(|wait| {
            let can_skip = wait <= 0.0;
            div()
                .id("skip-ad")
                .absolute()
                .right(px(layout.side))
                .bottom(px(layout.bar + 24.0 + skip_lift))
                .h(px(if is_small { 32.0 } else { 40.0 }))
                .px_4()
                .flex()
                .items_center()
                .gap_2()
                .rounded_full()
                .bg(black(0.6))
                .text_size(px(if is_small { 14.0 } else { 16.0 }))
                .when(self.is_pip(), InteractiveElement::occlude)
                .on_click(cx.listener(|this, _, _, cx| {
                    cx.stop_propagation();
                    this.skip_ad(cx);
                }))
                .when(can_skip, |button| {
                    button
                        .cursor_pointer()
                        .hover(|style| style.bg(black(0.85)))
                        .child("Skip")
                        .child(Icon::Next.view(20.0, white(1.0)))
                })
                .when(!can_skip, |button| {
                    button.text_color(white(0.7)).child(format!("Skip in {}", wait.ceil() as u32))
                })
        });
        Some(div().absolute().inset_0().child(card).children(skip).into_any_element())
    }

    // Below the spinner, which stays in the middle.
    pub(super) fn render_countdown(&self) -> Option<Div> {
        let countdown = self.countdown.is_on().then_some(&self.countdown)?;
        let (letters, height) = if self.is_small() { (12.0, 24.0) } else { (14.0, 28.0) };
        let line = div()
            .id("starts-in")
            .role(Role::Label)
            .aria_label(countdown.said.clone())
            .aria_live()
            .h(px(height))
            .px_3()
            .flex()
            .items_center()
            .rounded_full()
            .bg(black(0.6))
            .text_size(px(letters))
            .child(countdown.text.clone());
        let place = div().absolute().inset_0().flex().flex_col().items_center().justify_center();
        Some(place.child(div().flex_none().h(px(height + SPINNER + 2.0 * UNDER_SPINNER))).child(line))
    }

    // Most waits are over before it shows.
    pub fn render_spinner() -> impl IntoElement {
        let spinner = Icon::Spinner.view(SPINNER, white(0.9)).with_animation(
            "spinner",
            Animation::new(Duration::from_millis(900)).repeat(),
            |icon, turn| icon.with_transformation(Transformation::rotate(percentage(turn))),
        );
        div().absolute().inset_0().flex().items_center().justify_center().child(spinner).with_animation(
            "spinner-delay",
            Animation::new(SPINNER_DELAY),
            |spinner, time| spinner.opacity(if time < 1.0 { 0.0 } else { 1.0 }),
        )
    }
}

pub fn pill(id: &'static str, layout: &Layout) -> Stateful<Div> {
    div().id(id).group(id).h(px(layout.pill)).flex().flex_none().items_center().rounded_full().bg(layout.backdrop)
}

pub fn button(id: &'static str, icon: Icon, label: impl Into<KeyHint>, layout: &Layout) -> Stateful<Div> {
    let size = match (id, icon) {
        ("play", Icon::Play) => layout.play_icon,
        // The others fill more of their square.
        ("play", _) => layout.play_icon * 0.85,
        _ => layout.icon,
    };
    control(id, label, layout.pill, layout).child(icon.view(size, white(1.0)))
}

// Among others in the same pill.
pub(super) fn wide_button(id: &'static str, icon: Icon, label: impl Into<KeyHint>, layout: &Layout) -> Stateful<Div> {
    control(id, label, layout.button, layout).child(icon.view(layout.icon, white(1.0)))
}

pub(super) fn control(id: &'static str, label: impl Into<KeyHint>, width: f32, layout: &Layout) -> Stateful<Div> {
    let side = if width > layout.pill { 0.0 } else { 4.0 };
    div()
        .id(id)
        .group(id)
        .relative()
        .w(px(width))
        .h(px(layout.pill))
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .cursor_pointer()
        .tooltip(label.into().tooltip())
        .child(
            div()
                .absolute()
                .top(px(4.0))
                .bottom(px(4.0))
                .left(px(side))
                .right(px(side))
                .rounded_full()
                .group_hover(id, |style| style.bg(white(0.1))),
        )
}

use std::time::Duration;

use ferristube_backend::normalization;
use ferristube_innertube::AdEvent;
use ferristube_tidy::Part;
use gpui::prelude::*;
use gpui::{
    AnyElement, App, Context, FontWeight, HoverListenerMode, Hsla, ScrollDelta, ScrollEvent, Window, div, px, rgb,
};

use super::controls::{button, pill};
use super::layout::Layout;
use super::view::{PlayerView, Stage};
use crate::extensions::hides;
use crate::icons::Icon;
use crate::motion::{SLIDE, Transition};
use crate::settings::Settings;
use crate::shortcuts::Shortcut;
use crate::slider::{Slide, slide_area};
use crate::theme::white;
use crate::tooltip::tooltip;

const STEP: i32 = 5;
const WHEEL_STEP: f32 = 10.0;
// How far a touchpad moves for one step of a wheel.
const WHEEL_LINE: f32 = 40.0;
// Turning the sound on again always makes something audible.
const QUIETEST: i32 = 5;
const TRACK: f32 = 52.0;
const KNOB: f32 = 12.0;
const PADDING: f32 = 16.0;
// Where the knob is at 100%.
const FULL_AT: f32 = TRACK - KNOB / 2.0;
// What the slider has beyond that, for videos that are too quiet.
const BOOST_TRACK: f32 = 48.0;
const BOOST_COLOUR: u32 = 0xffa726;
// Between 100% and the first step beyond it, nothing happens. That is the stop a drag has to be pulled through.
const BOOST_FROM: f32 = FULL_AT + 16.0;
// Also for a drag that starts beyond the stop, so that a click never gets there.
const PULL: f32 = 8.0;
// More only makes the limiter work harder, without sounding louder.
const LOUDEST: i32 = 300;
const BOOST_STEP: i32 = 10;
const LOUDEST_AT: f32 = TRACK + BOOST_TRACK - KNOB / 2.0;
const NUMBER: f32 = 44.0;
const OPEN_TIME: Duration = Duration::from_millis(200);

pub struct VolumePanel {
    is_open: bool,
    is_group_hovered: bool,
    drag: Option<Drag>,
    // The arrow keys change the volume after a click on the slider, until it closes.
    has_keys: bool,
    pub width: Transition,
}

#[derive(Clone, Copy)]
struct Drag {
    // The volume from before it, for when it ends at zero.
    before: i32,
    at: f32,
    // Went through the stop at 100%.
    has_passed: bool,
}

impl Default for VolumePanel {
    fn default() -> Self {
        Self { is_open: false, is_group_hovered: false, drag: None, has_keys: false, width: Transition::at(0.0) }
    }
}

impl VolumePanel {
    pub fn is_open(&self) -> bool {
        self.is_open
    }

    pub fn is_dragged(&self) -> bool {
        self.drag.is_some()
    }

    fn percent_at(&mut self, at: f32) -> i32 {
        if at <= FULL_AT {
            if let Some(drag) = &mut self.drag {
                drag.has_passed = false;
            }
            return (((at - KNOB / 2.0) / (TRACK - KNOB)).clamp(0.0, 1.0) * 100.0) as i32;
        }
        let Some(drag) = &mut self.drag else { return 100 };
        let far = if drag.at > FULL_AT { BOOST_FROM.max(drag.at + PULL) } else { BOOST_FROM };
        drag.has_passed |= at >= far;
        if !drag.has_passed {
            return 100;
        }
        let part = ((at - BOOST_FROM) / (LOUDEST_AT - BOOST_FROM)).clamp(0.0, 1.0);
        let steps = (part * (LOUDEST - 100) as f32 / BOOST_STEP as f32).round() as i32;
        100 + steps.max(1) * BOOST_STEP
    }

    fn update(&mut self) {
        self.is_open &= self.is_group_hovered || self.is_dragged();
        self.has_keys &= self.is_open;
        self.width.go(if self.is_open { 1.0 } else { 0.0 }, OPEN_TIME, SLIDE);
    }
}

impl PlayerView {
    // Whole percents, like on the website.
    pub fn percent(cx: &App) -> i32 {
        (cx.global::<Settings>().volume * 100.0).round() as i32
    }

    pub fn is_silent(cx: &App) -> bool {
        cx.global::<Settings>().is_muted || Self::percent(cx) == 0
    }

    // How much louder or quieter than the original, before YouTube's normalization.
    pub fn volume(cx: &App) -> f32 {
        if Self::is_silent(cx) { 0.0 } else { Self::percent(cx) as f32 / 100.0 }
    }

    // The same, and up to 300% for a video that is boosted.
    fn level(&self, cx: &App) -> i32 {
        if self.is_boosted() { self.boost } else { Self::percent(cx) }
    }

    fn is_boosted(&self) -> bool {
        self.boost > 100 && matches!(self.stage, Stage::Video)
    }

    fn can_boost(&self, cx: &App) -> bool {
        matches!(self.stage, Stage::Video) && !self.is_small() && !hides(Part::VolumeBoost, cx)
    }

    pub(super) fn stop_boost(&mut self, cx: &App) {
        if self.boost > 100 {
            self.boost = 100;
            self.apply_volume(cx);
        }
    }

    fn set_volume(&mut self, percent: i32, is_muted: bool, cx: &mut Context<Self>) {
        self.boost = percent.clamp(100, LOUDEST);
        let was_silent = Self::is_silent(cx);
        let settings = cx.global_mut::<Settings>();
        settings.volume = percent.clamp(0, 100) as f32 / 100.0;
        settings.is_muted = is_muted;
        self.apply_volume(cx);
        let is_silent = Self::is_silent(cx);
        if self.has_ad_started() && was_silent != is_silent {
            self.report_ad(if is_silent { AdEvent::Mute } else { AdEvent::Unmute });
        }
        self.touch(cx);
        cx.notify();
    }

    pub(super) fn apply_volume(&self, cx: &App) {
        let volume = Self::volume(cx);
        if let Some(content) = &self.content {
            let boost = self.boost as f32 / 100.0;
            content.screen.playback.set_gain(volume * boost * normalization(content.audio.loudness_db));
        }
        if let Some(ad) = &self.ads.current
            && let Some(screen) = &ad.screen
        {
            screen.playback.set_gain(volume * ad.normalization);
        }
    }

    pub fn toggle_mute(&mut self, cx: &mut Context<Self>) {
        let percent = self.level(cx);
        if Self::is_silent(cx) {
            self.set_volume(percent.max(QUIETEST), false, cx);
        } else {
            self.set_volume(percent, true, cx);
        }
        self.save_settings(cx);
    }

    pub(super) fn toggle_mute_by_key(&mut self, cx: &mut Context<Self>) {
        self.toggle_mute(cx);
        match Self::is_silent(cx) {
            true => self.feedback.show(Icon::VolumeOff, Some("0%".into())),
            false => self.show_percent(Icon::VolumeHigh, cx),
        }
    }

    pub(super) fn step_volume(&mut self, is_louder: bool, cx: &mut Context<Self>) {
        let step = if is_louder { STEP } else { -STEP };
        let is_muted = cx.global::<Settings>().is_muted && !is_louder;
        self.set_volume(self.stepped(step, cx), is_muted, cx);
        self.save_settings(cx);
        self.show_percent(if is_louder { Icon::VolumeHigh } else { Icon::VolumeLow }, cx);
    }

    // Keys and the wheel stop at 100%, but they get back from what is louder.
    fn stepped(&self, step: i32, cx: &App) -> i32 {
        let level = self.level(cx);
        if step > 0 { (level + step).min(level.max(100)) } else { level + step }
    }

    fn show_percent(&mut self, icon: Icon, cx: &App) {
        let percent = self.level(cx);
        let icon = if Self::is_silent(cx) { Icon::VolumeOff } else { icon };
        self.feedback.show(icon, Some(format!("{percent}%").into()));
    }

    // Returns false for keys that don't belong to the slider.
    pub fn on_volume_key(&mut self, key: &str, cx: &mut Context<Self>) -> bool {
        let percent = match key {
            _ if !self.volume_panel.has_keys => return false,
            "left" => self.stepped(-STEP, cx),
            "right" => self.stepped(STEP, cx),
            "home" => 0,
            "end" => 100,
            _ => return false,
        };
        self.set_volume_by_hand(percent, cx);
        self.save_settings(cx);
        true
    }

    // Zero mutes, and anything above it makes sound again.
    fn set_volume_by_hand(&mut self, percent: i32, cx: &mut Context<Self>) {
        self.set_volume(percent, percent <= 0, cx);
    }

    // From another device.
    pub fn change_volume(&mut self, percent: u8, cx: &mut Context<Self>) {
        self.set_volume_by_hand(percent.into(), cx);
        self.save_settings(cx);
    }

    pub fn set_muted(&mut self, is_muted: bool, cx: &mut Context<Self>) {
        if Self::is_silent(cx) != is_muted {
            self.toggle_mute(cx);
        }
    }

    fn on_volume_wheel(&mut self, event: &ScrollEvent, _: &mut Window, cx: &mut Context<Self>) {
        if !self.volume_panel.is_open {
            return;
        }
        cx.stop_propagation();
        let step = match event.delta {
            ScrollDelta::Lines(lines) if lines.y == 0.0 => 0.0,
            ScrollDelta::Lines(lines) => WHEEL_STEP * lines.y.signum(),
            ScrollDelta::Pixels(pixels) => (f32::from(pixels.y) / WHEEL_STEP).clamp(-WHEEL_STEP, WHEEL_STEP),
        };
        if step.round() != 0.0 {
            self.set_volume_by_hand(self.stepped(step.round() as i32, cx), cx);
            self.save_settings(cx);
        }
    }

    // The page scrolls as usual, unless the person chose this.
    pub(super) fn on_wheel(&mut self, event: &ScrollEvent, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_sphere() && !self.is_small() {
            return self.zoom_view(event, window, cx);
        }
        let Some(step) = cx.global::<Settings>().playback.wheel_volume() else { return };
        cx.stop_propagation();
        let lines = match event.delta {
            ScrollDelta::Lines(lines) => lines.y.signum() * f32::from(lines.y != 0.0),
            ScrollDelta::Pixels(pixels) => (f32::from(pixels.y) / WHEEL_LINE).clamp(-1.0, 1.0),
        };
        let change = (lines * step * 100.0).round() as i32;
        if change != 0 {
            self.set_volume_by_hand(self.stepped(change, cx), cx);
            self.save_settings(cx);
            self.show_percent(if change > 0 { Icon::VolumeHigh } else { Icon::VolumeLow }, cx);
        }
    }

    fn on_volume_slide(&mut self, slide: Slide, can_boost: bool, window: &mut Window, cx: &mut Context<Self>) {
        let track = if can_boost { TRACK + BOOST_TRACK } else { TRACK };
        match slide {
            Slide::Hover(_) | Slide::Leave => return,
            Slide::Start(at) => {
                window.focus(&self.focus, cx);
                let at = at * track;
                let has_passed = self.is_boosted() && !Self::is_silent(cx);
                self.volume_panel.drag = Some(Drag { before: self.level(cx), at, has_passed });
                self.volume_panel.has_keys = true;
                let percent = self.volume_panel.percent_at(at);
                self.set_volume_by_hand(percent, cx);
            }
            Slide::Move(at) => {
                let percent = self.volume_panel.percent_at(at * track);
                self.set_volume_by_hand(percent, cx);
            }
            Slide::End(at) => {
                let percent = self.volume_panel.percent_at(at * track);
                let before = self.volume_panel.drag.take().map(|drag| drag.before);
                match percent {
                    0 => self.set_volume(before.unwrap_or(0), true, cx),
                    percent => self.set_volume(percent, false, cx),
                }
                self.save_settings(cx);
                self.volume_panel.update();
            }
        }
        cx.notify();
    }

    pub(super) fn on_left_controls_hover(&mut self, is_hovered: &bool, _: &mut Window, cx: &mut Context<Self>) {
        self.volume_panel.is_group_hovered = *is_hovered;
        self.volume_panel.update();
        cx.notify();
    }

    pub fn is_volume_dragged(&self) -> bool {
        self.volume_panel.is_dragged()
    }

    // The same control for a video that something else plays. It has to observe this view.
    pub fn volume_control(&self, layout: &Layout, window: &Window, cx: &Context<Self>) -> AnyElement {
        if self.volume_panel.width.is_running() {
            window.request_animation_frame();
        }
        div()
            .id("volume-control")
            .hover_listener_mode(HoverListenerMode::InputModalityIndependent)
            .on_hover(cx.listener(Self::on_left_controls_hover))
            .child(self.render_volume(layout, false, cx))
            .into_any_element()
    }

    // How much wider the slider makes the controls.
    pub(super) fn slider_room(&self, cx: &App) -> f32 {
        let boost = if self.can_boost(cx) { BOOST_TRACK } else { 0.0 };
        TRACK + PADDING + boost + if self.is_boosted() { NUMBER } else { 0.0 }
    }

    pub(super) fn render_player_volume(&self, layout: &Layout, cx: &Context<Self>) -> impl IntoElement + use<> {
        self.render_volume(layout, self.can_boost(cx), cx)
    }

    fn render_volume(&self, layout: &Layout, can_boost: bool, cx: &Context<Self>) -> impl IntoElement + use<> {
        let is_silent = Self::is_silent(cx);
        let volume = Self::volume(cx);
        let boost = (can_boost && self.is_boosted() && !is_silent).then_some(self.boost);
        let icon = match Self::percent(cx) {
            _ if is_silent => Icon::VolumeOff,
            51.. => Icon::VolumeHigh,
            _ => Icon::VolumeLow,
        };
        let open = self.volume_panel.width.value();
        let track = if can_boost { TRACK + BOOST_TRACK } else { TRACK };
        let knob = match boost {
            Some(boost) => {
                let part = (boost - 100) as f32 / (LOUDEST - 100) as f32;
                BOOST_FROM + part * (LOUDEST_AT - BOOST_FROM) - KNOB / 2.0
            }
            None => (TRACK - KNOB) * volume,
        };
        let filled = |from: f32, to: f32, colour: Hsla| {
            div().absolute().left(px(from)).w(px((to - from).max(0.0))).h_full().rounded_full().bg(colour)
        };
        let boost_colour = Hsla::from(rgb(BOOST_COLOUR));
        let number = boost.map(|boost| {
            div()
                .w(px(NUMBER))
                .flex_none()
                .flex()
                .justify_end()
                .pr_3()
                .text_size(px(13.0))
                .font_weight(FontWeight::MEDIUM)
                .text_color(boost_colour)
                .child(format!("{boost}%"))
        });
        let width = track + PADDING + if number.is_some() { NUMBER } else { 0.0 };
        let this = cx.weak_entity();
        let slider = div()
            .id("volume-slider")
            .relative()
            .w(px(track))
            .flex_none()
            .h_full()
            .flex()
            .items_center()
            .cursor_pointer()
            .tooltip(tooltip("Volume"))
            .child(
                div()
                    .relative()
                    .w_full()
                    .h(px(2.0))
                    .rounded_full()
                    .when(!can_boost, |line| line.bg(white(0.2)))
                    .when(can_boost, |line| {
                        line.child(filled(0.0, FULL_AT, white(0.2))).child(filled(
                            TRACK,
                            track,
                            boost_colour.opacity(0.4),
                        ))
                    })
                    .child(filled(0.0, knob.min(FULL_AT), white(1.0)))
                    .when(boost.is_some(), |line| line.child(filled(TRACK, knob, boost_colour))),
            )
            .child(div().absolute().left(px(knob)).size(px(KNOB)).rounded_full().bg(match boost {
                Some(_) => boost_colour,
                None => white(1.0),
            }))
            .child(slide_area(self.volume_panel.is_dragged(), false, move |slide, window, cx| {
                let _ = this.update(cx, |this, cx| this.on_volume_slide(slide, can_boost, window, cx));
            }));
        pill("volume", layout)
            .hover_listener_mode(HoverListenerMode::InputModalityIndependent)
            .on_hover(cx.listener(|this, is_hovered: &bool, _, cx| {
                if *is_hovered {
                    this.volume_panel.is_open = true;
                    this.volume_panel.is_group_hovered = true;
                    this.volume_panel.update();
                    cx.notify();
                }
            }))
            .on_scroll(cx.listener(Self::on_volume_wheel))
            .child(
                button("mute", icon, (if is_silent { "Unmute" } else { "Mute" }, Shortcut::Mute), layout)
                    .on_click(cx.listener(|this, _, _, cx| this.toggle_mute(cx))),
            )
            .when(open > 0.0, |pill| {
                pill.child(div().h_full().w(px(width * open)).flex().overflow_hidden().child(slider).children(
                    // Beside the slider, whose end keeps some room.
                    number.map(|number| div().h_full().flex().items_center().ml_auto().child(number)),
                ))
            })
    }
}

use std::iter;

use ferristube_enhancer::Filters;
use ferristube_gpui_sys::{SYSTEM, shows_hdr};
use ferristube_innertube::Av1;
use gpui::prelude::*;
use gpui::{Context, Div, SharedString, Window, div, px};

use super::SettingsPage;
use super::general::Choice;
use super::numbers::Number;
use super::options::Range;
use super::rows::{card, dependent, heading, row, small};
use super::toggles::PLAYBACK;
use crate::saved_playback::{PICTURE, QUALITIES, SPEEDS, WHEEL_STEPS};
use crate::settings::Settings;
use crate::theme::Theme;

pub const HDR: (&str, &str, &str) = (
    "hdr",
    "HDR",
    SYSTEM.words(
        "Plays videos in HDR when they have it. This display is in HDR mode, so you'll see it.",
        "Plays videos in HDR when they have it. This display can show it.",
    ),
);

const HDR_NOT_SHOWN: &str = SYSTEM.words(
    "Plays videos in HDR when they have it and your display is in HDR mode. This one isn't. If it supports HDR, you can \
     turn that on in Windows' display settings.",
    "Plays videos in HDR when they have it and your display can show it. This one can't right now.",
);

pub const HDR_EVERYWHERE: (&str, &str, &str) = (
    "hdr-everywhere",
    "Offer HDR on every display",
    "Also lists HDR qualities when your display can't show HDR. FerrisTube then fits their colors to it.",
);

pub const ANIMATES: (&str, &str, &str) = (
    "animates-full-screen",
    "Animate full screen",
    "The video grows from its place until it fills the display, and shrinks back when you leave.",
);

pub static ANIMATION_SPEED: Number = Number {
    id: "full-screen-speed",
    name: "Speed",
    description: Some("How long it takes. Less is faster."),
    range: Range { min: 100.0, max: 800.0, step: 10.0 },
    unit: "ms",
    get: |settings| f64::from(settings.full_screen_speed),
    set: |settings, speed| settings.full_screen_speed = speed as f32,
};

pub const QUALITY: (&str, &str, &str) =
    ("default-quality", "Default quality", "If a video doesn't have it, the closest one is used.");

pub const AV1: (&str, &str, &str) = (
    "av1",
    "AV1",
    "Needs less data than other video formats. If your computer has no hardware for it, videos can stutter. Applies from \
     the next video on.",
);

const AV1_CHOICES: [(Av1, &str); 3] =
    [(Av1::Auto, "Auto (recommended)"), (Av1::Sd, "Prefer AV1 for SD"), (Av1::Always, "Always prefer AV1")];

pub static DEFAULT_SPEED: Number = Number {
    id: "default-speed",
    name: "Default playback speed",
    description: None,
    range: Range { min: *SPEEDS.start(), max: *SPEEDS.end(), step: 0.05 },
    unit: "x",
    get: |settings| settings.playback.speed,
    set: |settings, speed| settings.playback.speed = speed,
};

pub static WHEEL_STEP: Number = Number {
    id: "wheel-step",
    name: "Volume change per wheel step",
    description: None,
    range: Range { min: *WHEEL_STEPS.start(), max: *WHEEL_STEPS.end(), step: 1.0 },
    unit: "%",
    get: |settings| settings.playback.wheel_step,
    set: |settings, step| settings.playback.wheel_step = step,
};

const PICTURE_HOW: &str =
    "For every video. To change only the one you're watching, open Picture in the player\u{2019}s settings.";

macro_rules! picture_number {
    ($index:literal, $part:ident) => {
        Number {
            id: PICTURE[$index].id,
            name: PICTURE[$index].name,
            description: None,
            range: Range {
                min: PICTURE[$index].range.0 as f64 * 100.0,
                max: PICTURE[$index].range.1 as f64 * 100.0,
                step: 5.0,
            },
            unit: "%",
            get: |settings| (f64::from(settings.playback.picture.$part) * 100.0).round(),
            set: |settings, percent| settings.playback.picture.$part = Filters::round((percent / 100.0) as f32),
        }
    };
}

pub static PICTURE_NUMBERS: [Number; 4] = [
    picture_number!(0, brightness),
    picture_number!(1, contrast),
    picture_number!(2, saturation),
    picture_number!(3, sharpness),
];

impl SettingsPage {
    pub(super) fn render_playback(&self, theme: &Theme, window: &Window, cx: &Context<Self>) -> Div {
        let [videos, sound, captions] = &PLAYBACK;
        let is_wheel_used = cx.global::<Settings>().playback.wheel_changes_volume;
        let usual = vec![
            self.render_quality(theme, window, cx),
            self.render_av1(theme, window, cx),
            self.render_setting_number(&DEFAULT_SPEED, None, theme, cx),
        ];
        let wheel_step = vec![self.render_setting_number(&WHEEL_STEP, Some(is_wheel_used), theme, cx)];
        div()
            .child(self.render_toggle_group(videos, usual, theme, cx))
            .child(self.render_channel_speeds(theme, cx))
            .child(self.render_toggle_group(sound, wheel_step, theme, cx))
            .child(self.render_toggle_group(captions, Vec::new(), theme, cx))
            .child(self.render_hdr(theme, window, cx))
            .when(SYSTEM.animates_full_screen, |page| page.child(self.render_full_screen(theme, cx)))
            .child(self.render_screenshot_folder(theme, cx))
    }

    fn render_hdr(&self, theme: &Theme, window: &Window, cx: &Context<Self>) -> Div {
        let settings = cx.global::<Settings>();
        let (is_on, is_everywhere) = (settings.hdr, settings.hdr_everywhere);
        let (id, name, shown) = HDR;
        let description = if shows_hdr(window) { shown } else { HDR_NOT_SHOWN };
        let switch = self.switch_row(id, name, Some(description), is_on, true, theme, cx).on_click(cx.listener(
            move |_, _, _, cx| {
                cx.global_mut::<Settings>().hdr = !is_on;
                cx.global::<Settings>().save(cx);
                cx.refresh_windows();
            },
        ));
        let (id, name, description) = HDR_EVERYWHERE;
        let everywhere = self.switch_row(id, name, Some(description), is_everywhere, is_on, theme, cx).on_click(
            cx.listener(move |_, _, _, cx| {
                cx.global_mut::<Settings>().hdr_everywhere = !is_everywhere;
                cx.global::<Settings>().save(cx);
                cx.refresh_windows();
            }),
        );
        div()
            .child(heading("Picture", None, theme))
            .when(SYSTEM.has_hdr, |picture| {
                picture.child(card(theme).mb_4().child(switch).child(dependent(everywhere, is_on).pl_6()))
            })
            .child(
                card(theme)
                    .child(small(PICTURE_HOW, theme).px(px(14.0)).pt_2())
                    .children(PICTURE_NUMBERS.iter().map(|part| self.render_setting_number(part, None, theme, cx))),
            )
    }

    fn render_full_screen(&self, theme: &Theme, cx: &Context<Self>) -> Div {
        let is_on = cx.global::<Settings>().animates_full_screen;
        let (id, name, description) = ANIMATES;
        let switch = self.switch_row(id, name, Some(description), is_on, true, theme, cx).on_click(cx.listener(
            move |_, _, _, cx| {
                cx.global_mut::<Settings>().animates_full_screen = !is_on;
                cx.global::<Settings>().save(cx);
                cx.notify();
            },
        ));
        div().child(heading("Full screen", None, theme)).child(
            card(theme).child(switch).child(self.render_setting_number(&ANIMATION_SPEED, Some(is_on), theme, cx)),
        )
    }

    fn render_av1(&self, theme: &Theme, window: &Window, cx: &Context<Self>) -> Div {
        let now = cx.global::<Settings>().playback.av1;
        let chosen = AV1_CHOICES.iter().position(|(choice, _)| *choice == now);
        let (id, name, description) = AV1;
        let choice = Choice {
            menu: ("playback", id),
            names: || AV1_CHOICES.iter().map(|(_, name)| (*name).into()).collect(),
            count: AV1_CHOICES.len(),
            chosen,
            name: chosen.map_or("", |index| AV1_CHOICES[index].1).into(),
        };
        let menu = self.render_dropdown(choice, theme, window, cx, |index, cx| {
            if let Some((av1, _)) = AV1_CHOICES.get(index) {
                Self::change_playback(|playback| playback.av1 = *av1, cx);
            }
        });
        let row = row(("av1-row", 1_usize), name, Some(description), theme).child(menu);
        div().child(self.marked(row, id, theme, cx))
    }

    fn render_quality(&self, theme: &Theme, window: &Window, cx: &Context<Self>) -> Div {
        let chosen = cx.global::<Settings>().playback.quality;
        let quality_name = |rows: u32| SharedString::from(format!("{rows}p"));
        let choice = Choice {
            menu: ("playback", QUALITY.0),
            names: || iter::once("Auto".into()).chain(QUALITIES.map(quality_name)).collect(),
            count: QUALITIES.len() + 1,
            chosen: chosen.map_or(Some(0), |chosen| QUALITIES.iter().position(|rows| *rows == chosen).map(|at| at + 1)),
            name: chosen.map_or("Auto".into(), quality_name),
        };
        let menu = self.render_dropdown(choice, theme, window, cx, |index, cx| {
            let quality = index.checked_sub(1).and_then(|index| QUALITIES.get(index)).copied();
            Self::change_playback(|playback| playback.quality = quality, cx);
        });
        let (id, name, description) = QUALITY;
        let row = row(("quality-row", 1_usize), name, Some(description), theme).child(menu);
        div().child(self.marked(row, id, theme, cx))
    }
}

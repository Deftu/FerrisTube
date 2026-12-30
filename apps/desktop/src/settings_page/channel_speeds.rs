use ferristube_enhancer::ChannelSpeed;
use gpui::prelude::*;
use gpui::{Context, Div, SharedString, Stateful, div, px};

use super::SettingsPage;
use super::rows::{card, heading};
use crate::form::focusable;
use crate::icons::Icon;
use crate::saved_playback::{SPEEDS, SavedPlayback};
use crate::settings::Settings;
use crate::theme::Theme;
use crate::tooltip::tooltip;

const STEP: f64 = 0.05;
pub const CHANNEL_SPEEDS: (&str, &str, &str) = (
    "channel-speeds",
    "Speed for each channel",
    "Pick a speed in the player\u{2019}s settings, then turn on \u{201c}Always play this channel\u{201d} there.",
);

impl SettingsPage {
    pub(super) fn change_playback(edit: impl FnOnce(&mut SavedPlayback), cx: &mut Context<Self>) {
        edit(&mut cx.global_mut::<Settings>().playback);
        cx.global::<Settings>().save(cx);
        cx.notify();
    }

    pub(super) fn render_channel_speeds(&self, theme: &Theme, cx: &Context<Self>) -> Div {
        let speeds = &cx.global::<Settings>().playback.channel_speeds;
        let rows: Vec<_> = speeds
            .all()
            .rev()
            .enumerate()
            .map(|(index, kept)| Self::render_channel_speed(index, kept, theme, cx))
            .collect();
        let (id, name, how) = CHANNEL_SPEEDS;
        let part = div().relative().child(heading(name, Some(how), theme));
        let part = part.when(!rows.is_empty(), |part| part.child(card(theme).children(rows)));
        self.marked(part, id, theme, cx)
    }

    fn render_channel_speed(index: usize, kept: &ChannelSpeed, theme: &Theme, cx: &Context<Self>) -> Div {
        let name = SharedString::from(kept.name.clone());
        let label = if kept.speed == 1.0 { "Normal".into() } else { SharedString::from(format!("{}x", kept.speed)) };
        let step = |id: &'static str, sign: &'static str, help: &'static str, step: f64| {
            let speed = (((kept.speed + step) * 100.0).round() / 100.0).clamp(*SPEEDS.start(), *SPEEDS.end());
            let channel = kept.channel.clone();
            small_button((id, index), help, theme).child(sign).on_click(cx.listener(move |_, _, _, cx| {
                Self::change_playback(|playback| playback.channel_speeds.change(&channel, speed), cx);
            }))
        };
        let channel = kept.channel.clone();
        let remove = small_button(("forget-speed", index), "Remove", theme)
            .child(Icon::Close.view(20.0, theme.text))
            .aria_label(format!("Remove {name}"))
            .on_click(cx.listener(move |_, _, _, cx| {
                Self::change_playback(|playback| playback.channel_speeds.forget(&channel), cx);
            }));
        div()
            .min_h(px(48.0))
            .pl(px(16.0))
            .pr_2()
            .flex()
            .items_center()
            .gap_1()
            .child(div().flex_1().min_w_0().truncate().child(name))
            .child(step("slower", "−", "Slower", -STEP))
            .child(div().w(px(56.0)).flex_none().flex().justify_center().child(label))
            .child(step("faster", "+", "Faster", STEP))
            .child(remove.ml_2())
    }
}

fn small_button(id: (&'static str, usize), help: &'static str, theme: &Theme) -> Stateful<Div> {
    let hover = theme.chip_hover;
    focusable(id, theme)
        .size(px(36.0))
        .flex()
        .items_center()
        .justify_center()
        .rounded_full()
        .hover(move |style| style.bg(hover))
        .tooltip(tooltip(help))
        .aria_label(help)
}

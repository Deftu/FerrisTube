use ferristube_enhancer::ChannelSpeed;
use ferristube_tidy::Part;
use gpui::prelude::*;
use gpui::{App, Context, Div, Role, SharedString, Stateful, Toggled, div, px};

use super::menu::setting_row;
use super::view::PlayerView;
use crate::extensions::hides;
use crate::form::switch_track;
use crate::settings::Settings;

// Why the video plays at the speed it has.
pub struct UsualSpeed {
    // Goes on to the next video.
    chosen: f64,
    // For this video, which a channel's speed leaves alone then.
    is_picked: bool,
    of_channel: Option<f64>,
}

impl Default for UsualSpeed {
    fn default() -> Self {
        Self { chosen: 1.0, is_picked: false, of_channel: None }
    }
}

impl PlayerView {
    // Picked by hand.
    pub fn set_speed(&mut self, speed: f64, cx: &mut Context<Self>) {
        self.usual_speed.chosen = speed;
        self.usual_speed.is_picked = true;
        self.play_at(speed, cx);
    }

    // As another device played it. The speed there can belong to the channel, so it's only for this video.
    pub fn go_on_at(&mut self, speed: f64, cx: &mut Context<Self>) {
        self.usual_speed.is_picked = true;
        if (self.speed - speed).abs() > f64::EPSILON {
            self.play_at(speed, cx);
        }
    }

    pub(super) fn forget_picked_speed(&mut self) {
        self.usual_speed.is_picked = false;
        self.usual_speed.of_channel = None;
    }

    // For a video that is about to load. Its channel isn't known yet.
    pub(super) fn start_speed(&mut self, cx: &mut Context<Self>) {
        if !self.usual_speed.is_picked {
            let speed = self.usual_speed.of_channel.unwrap_or_else(|| self.speed_of_most(cx));
            self.play_at(speed, cx);
        }
    }

    fn speed_of_most(&self, cx: &App) -> f64 {
        let usual = cx.global::<Settings>().playback.speed;
        if usual == 1.0 { self.usual_speed.chosen } else { usual }
    }

    // Once the channel is known, and when the saved speeds change.
    pub(super) fn follow_channel_speed(&mut self, cx: &mut Context<Self>) {
        let of_channel = self.channel_speed(cx);
        if self.usual_speed.of_channel == of_channel {
            return;
        }
        self.usual_speed.of_channel = of_channel;
        if !self.usual_speed.is_picked && !self.is_or_was_live() {
            let speed = of_channel.unwrap_or_else(|| self.speed_of_most(cx));
            self.play_at(speed, cx);
        }
    }

    fn channel_speed(&self, cx: &App) -> Option<f64> {
        let (channel, _) = self.facts.channel.as_ref()?;
        if hides(Part::ChannelSpeed, cx) {
            return None;
        }
        cx.global::<Settings>().playback.channel_speeds.of(channel)
    }

    fn toggle_channel_speed(&mut self, is_kept: bool, cx: &mut Context<Self>) {
        let Some((channel, name)) = self.facts.channel.clone() else { return };
        // This video goes on as it is.
        self.usual_speed.is_picked = true;
        let speed = self.speed;
        let speeds = &mut cx.global_mut::<Settings>().playback.channel_speeds;
        if is_kept {
            speeds.forget(&channel);
        } else {
            speeds.keep(ChannelSpeed { channel: channel.to_string(), name: name.to_string(), speed });
        }
        self.save_settings(cx);
        cx.notify();
    }

    pub(super) fn render_channel_speed(&self, cx: &Context<Self>) -> Option<Stateful<Div>> {
        let is_offered = !hides(Part::ChannelSpeed, cx) && !self.is_or_was_live();
        self.facts.channel.as_ref().filter(|_| is_offered)?;
        let is_kept = self.channel_speed(cx) == Some(self.speed);
        let label: SharedString = match self.speed {
            1.0 => "Always play this channel at normal speed".into(),
            speed => format!("Always play this channel at {speed}x").into(),
        };
        Some(
            setting_row("channel-speed")
                .role(Role::Switch)
                .aria_label(label.clone())
                .aria_toggled(if is_kept { Toggled::True } else { Toggled::False })
                .child(div().flex_1().min_w_0().text_size(px(12.0)).line_height(px(16.0)).child(label))
                .child(switch_track(is_kept, &self.dark))
                .on_click(cx.listener(move |this, _, _, cx| {
                    cx.stop_propagation();
                    this.toggle_channel_speed(is_kept, cx);
                })),
        )
    }
}

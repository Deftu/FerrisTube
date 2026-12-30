use ferristube_enhancer::ChannelSpeed;
use ferristube_tidy::Part;
use gpui::prelude::*;
use gpui::{App, Context, Div, Role, SharedString, Stateful, Toggled, div, px};

use super::menu::setting_row;
use super::view::PlayerView;
use crate::extensions::hides;
use crate::form::switch_track;
use crate::settings::Settings;

impl PlayerView {
    // Picked by hand.
    pub fn set_speed(&mut self, speed: f64, cx: &mut Context<Self>) {
        self.usual_speed.pick(speed);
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
        self.usual_speed.forget();
    }

    // For a video that is about to load. Its channel isn't known yet.
    pub(super) fn start_speed(&mut self, cx: &mut Context<Self>) {
        if !self.usual_speed.is_picked {
            let speed = self.usual_speed.speed(cx.global::<Settings>().playback.speed);
            self.play_at(speed, cx);
        }
    }

    // Once the channel is known, and when the saved speeds change.
    pub(super) fn follow_channel_speed(&mut self, cx: &mut Context<Self>) {
        let of_channel = self.channel_speed(cx);
        let speed = self.usual_speed.follow(of_channel, cx.global::<Settings>().playback.speed);
        if let Some(speed) = speed.filter(|_| !self.is_or_was_live()) {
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

use ferristube_enhancer::ChannelSpeed;
use ferristube_text as text;
use ferristube_tidy::Part;
use ferristube_ui::icons::Icon;
use gpui::{App, Context};

use super::Player;
use crate::settings::Settings;
use crate::sheet::Entry;
use crate::tools::hides;

impl Player {
    pub(super) fn set_speed(&mut self, speed: f64, cx: &mut Context<Self>) {
        self.usual_speed.pick(speed);
        self.play_at(speed, cx);
    }

    // For another video. Its channel isn't known yet.
    pub(super) fn start_speed(&mut self, cx: &App) {
        self.usual_speed.forget();
        self.speed = self.usual_speed.speed(cx.global::<Settings>().playback.speed);
    }

    fn channel_speed(&self, cx: &App) -> Option<f64> {
        let (channel, _) = self.watch.read(cx).channel()?;
        if hides(Part::ChannelSpeed, cx) {
            return None;
        }
        cx.global::<Settings>().playback.channel_speeds.of(channel)
    }

    // Once the channel is known, and when the saved speeds change.
    pub(super) fn follow_channel_speed(&mut self, cx: &mut Context<Self>) {
        let speed = self.usual_speed.follow(self.channel_speed(cx), cx.global::<Settings>().playback.speed);
        if let Some(speed) = speed.filter(|_| !self.is_live()) {
            self.play_at(speed, cx);
        }
    }

    pub(super) fn channel_speed_entry(&self, cx: &Context<Self>) -> Option<Entry> {
        self.watch.read(cx).channel().filter(|_| !hides(Part::ChannelSpeed, cx))?;
        let is_kept = self.channel_speed(cx) == Some(self.speed);
        let toggle = Self::act(cx, move |this, cx| this.toggle_channel_speed(is_kept, cx));
        Some(Entry::new(Icon::Account, text::player::CHANNEL_SPEED.get(), toggle).set_to(if is_kept {
            text::common::ON.get()
        } else {
            text::common::OFF.get()
        }))
    }

    fn toggle_channel_speed(&mut self, is_kept: bool, cx: &mut Context<Self>) {
        let channel = self.watch.read(cx).channel().map(|(channel, name)| (channel.to_owned(), name.to_string()));
        let Some((channel, name)) = channel else { return };
        // This video goes on as it is.
        self.usual_speed.is_picked = true;
        let speed = self.speed;
        let change = |settings: &mut Settings| {
            let speeds = &mut settings.playback.channel_speeds;
            if is_kept {
                speeds.forget(&channel);
            } else {
                speeds.keep(ChannelSpeed { channel: channel.clone(), name, speed });
            }
        };
        Settings::change(change, cx);
        cx.notify();
    }
}

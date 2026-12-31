use std::time::Duration;

use ferristube_backend::devices::seconds;
use ferristube_link::{Command, Phase};
use ferristube_media_sys::Press;
use gpui::Context;

use super::{Airing, OnAir};
use crate::devices::{Devices, Elsewhere};
use crate::navigation::Place;
use crate::root::Root;
use crate::shortcuts::Shortcut;

const LOUDER: i32 = 5;

// Of the keyboard, for a video that another device plays.
#[derive(Clone, Copy)]
pub enum Key {
    Press(Press),
    Mute,
    Louder,
    Quieter,
}

impl Key {
    pub fn of(shortcut: Shortcut) -> Option<Self> {
        Some(match shortcut {
            Shortcut::PlayPause => Self::Press(Press::Toggle),
            Shortcut::Back5 => Self::Press(Press::SeekBy(-5.0)),
            Shortcut::Forward5 => Self::Press(Press::SeekBy(5.0)),
            Shortcut::Back10 => Self::Press(Press::SeekBy(-10.0)),
            Shortcut::Forward10 => Self::Press(Press::SeekBy(10.0)),
            Shortcut::PreviousVideo => Self::Press(Press::Previous),
            Shortcut::NextVideo => Self::Press(Press::Next),
            Shortcut::Mute => Self::Mute,
            Shortcut::Louder => Self::Louder,
            Shortcut::Quieter => Self::Quieter,
            _ => return None,
        })
    }
}

impl Root {
    // The one place that decides whether a key is for this computer or for the device that has the video. Returns
    // false if it's for this one.
    pub fn press_there(&self, key: Key, cx: &mut Context<Self>) -> bool {
        let devices = Devices::of(cx);
        let Some(Elsewhere { target, playback: Some(playback), .. }) = devices.read(cx).with_keys() else {
            return false;
        };
        let video = playback.video.id;
        // A held key goes on from its own last press, not from what the device said before it.
        let told = devices.read(cx).just_told(target).cloned();
        let is_active = match told {
            Some(Command::Play) => true,
            Some(Command::Pause) => false,
            _ => playback.phase.is_active(),
        };
        let volume = match told {
            Some(Command::Volume { percent }) => percent,
            _ => playback.volume,
        };
        let is_muted = match told {
            Some(Command::Mute { is_muted }) => is_muted,
            Some(Command::Volume { .. }) => false,
            _ => playback.is_muted,
        };
        let position_now = match told {
            Some(Command::Seek { video: sought, position }) if sought == video => position,
            _ => playback.position_now(),
        };
        let is_ad = playback.phase == Phase::Ad;
        let seek = |position: Duration| {
            let length = playback.length.filter(|_| !is_ad)?;
            Some(Command::Seek { video, position: position.min(length) })
        };
        let louder = |by: i32| {
            let percent = (i32::from(volume) + by).clamp(0, 100);
            Some(Command::Volume { percent: percent as u8 })
        };
        let command = match key {
            Key::Press(Press::Play) => Some(Command::Play),
            Key::Press(Press::Toggle) if !is_active => Some(Command::Play),
            Key::Press(Press::Toggle | Press::Pause | Press::Stop) => Some(Command::Pause),
            Key::Press(Press::Next) => (!is_ad).then_some(Command::Next { from: video }),
            Key::Press(Press::Previous) => (!is_ad).then_some(Command::Previous { from: video }),
            Key::Press(Press::SeekTo(position)) => seek(seconds(position)),
            Key::Press(Press::SeekBy(by)) => seek(seconds((position_now.as_secs_f64() + by).max(0.0))),
            Key::Mute => Some(Command::Mute { is_muted: !is_muted && volume > 0 }),
            Key::Louder => louder(LOUDER),
            Key::Quieter => louder(-LOUDER),
        };
        if let Some(command) = command {
            devices.update(cx, |devices, cx| devices.command(target, command, cx));
        }
        true
    }

    pub fn on_media_press(&mut self, press: Press, cx: &mut Context<Self>) {
        if self.press_there(Key::Press(press), cx) {
            return;
        }
        let (player, shorts) = (self.player().clone(), self.shorts().clone());
        let is_short = matches!(self.place(), Place::Short(_));
        let on_air = if is_short { shorts.read(cx).on_air(cx) } else { player.read(cx).on_air() };
        let (is_playing, is_ad, position) = match on_air {
            OnAir::Nothing => return,
            OnAir::Loading { is_playing } => (is_playing, false, 0.0),
            OnAir::Video(Airing { is_playing, is_ad, position, .. }) => (is_playing, is_ad, position),
        };
        let wind = |to: Option<f64>, by: f64, cx: &mut Context<Self>| {
            if is_short {
                shorts.update(cx, |shorts, cx| shorts.seek(to.unwrap_or(position + by), cx));
            } else {
                player.update(cx, |player, cx| match to {
                    Some(to) => player.go_to(to, cx),
                    None => player.go_by(by, cx),
                });
            }
        };
        match press {
            Press::Play => self.set_playing(true, cx),
            Press::Toggle if !is_playing => self.set_playing(true, cx),
            // Also stops the countdown to the next video.
            Press::Pause | Press::Stop | Press::Toggle => self.pause(cx),
            // An ad can't be passed over, like with the player's own buttons.
            Press::Next | Press::Previous if is_ad => {}
            Press::Next | Press::Previous if is_short => {
                let direction = if press == Press::Next { 1 } else { -1 };
                shorts.update(cx, |shorts, cx| shorts.step(direction, cx));
            }
            Press::Next | Press::Previous => self.play_neighbour(press == Press::Next, cx),
            Press::SeekTo(position) => wind(Some(position), 0.0, cx),
            Press::SeekBy(seconds) => wind(None, seconds, cx),
        }
    }
}

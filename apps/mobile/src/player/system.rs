use std::time::Duration;

use ferristube_media_sys::{Buttons, Controls, Media, Press};
use futures::StreamExt;
use gpui::{Context, SharedString, Task};

use super::{Player, Stage};
use crate::Phone;

// The notification, the lock screen and the buttons of headphones. While something plays, the phone also keeps other apps
// quiet and its screen on.
#[derive(Default)]
pub struct System {
    controls: Option<Controls>,
    presses: Option<Task<()>>,
    awake: Option<Task<()>>,
    has_failed: bool,
    told: Option<Told>,
}

#[derive(PartialEq)]
struct Told {
    id: SharedString,
    is_playing: bool,
    is_ad: bool,
    has_next: bool,
    has_previous: bool,
}

impl System {
    pub fn clear(&mut self) {
        self.told = None;
        self.awake = None;
        if let Some(controls) = &self.controls {
            controls.clear();
        }
    }

    // It counts on by itself, so it has to hear about a jump.
    pub fn forget(&mut self) {
        self.told = None;
    }

    fn start(&mut self, cx: &Context<Player>) {
        if !Controls::IS_SUPPORTED || self.controls.is_some() || self.has_failed {
            return;
        }
        match Controls::start(None, cx.global::<Phone>().folders.cache.join("media-controls")) {
            Ok((controls, mut presses)) => {
                self.controls = Some(controls);
                self.presses = Some(cx.spawn(async move |this, cx| {
                    while let Some(press) = presses.next().await {
                        if this.update(cx, |this, cx| this.on_press(press, cx)).is_err() {
                            return;
                        }
                    }
                }));
            }
            Err(error) => {
                log::warn!("the phone doesn't show what plays: {error:#}");
                self.has_failed = true;
            }
        }
    }
}

impl Player {
    pub(super) fn tell_system(&mut self, cx: &mut Context<Self>) {
        let is_playing = self.is_playing();
        if is_playing != self.system.awake.is_some() {
            self.system.awake = is_playing.then(|| {
                let guard = cx.prevent_idle_sleep("A video plays");
                cx.spawn(async move |_, _| {
                    // Held until this task is dropped.
                    let _guard = guard.await;
                    std::future::pending::<()>().await;
                })
            });
        }
        let is_ad = matches!(self.stage, Stage::Ad);
        let (has_next, has_previous) = (self.has_next(cx), !self.before.is_empty());
        let (Some(video), Some(status)) = (&self.video, self.status()) else { return };
        let now = Told { id: video.id.clone(), is_playing, is_ad, has_next, has_previous };
        // Until something has played, the buttons belong to other apps.
        if self.system.told.as_ref() == Some(&now) || (self.system.controls.is_none() && !is_playing) {
            return;
        }
        let is_live = self.is_live();
        let length = Some(self.duration()).filter(|length| *length > 0.0 && !is_live);
        let title = self.content.as_ref().map(|content| content.found.title.clone()).filter(|title| !title.is_empty());
        let media = Media {
            title: title.unwrap_or_else(|| video.title.to_string()),
            channel: video.channel.as_ref().map(ToString::to_string),
            is_live,
            is_playing,
            position: Duration::from_secs_f64(status.position.max(0.0)),
            length: length.map(Duration::from_secs_f64),
            speed: if is_ad { 1.0 } else { self.rate() },
            buttons: Buttons { has_next, has_previous, can_seek: !is_ad && !is_live },
        };
        self.system.start(cx);
        if let Some(controls) = &self.system.controls {
            controls.show(media);
        }
        self.system.told = Some(now);
    }

    fn on_press(&mut self, press: Press, cx: &mut Context<Self>) {
        // The sound stays with the app, which the person has to open first.
        if !self.is_visible && matches!(press, Press::Play | Press::Toggle) && !self.is_playing() {
            return;
        }
        match press {
            Press::Play => self.set_playing(true, cx),
            Press::Pause => self.set_playing(false, cx),
            Press::Toggle => self.set_playing(!self.is_playing(), cx),
            Press::SeekBy(way) => {
                let position = self.status().map_or(0.0, |status| status.position);
                self.seek(position + way, cx);
            }
            Press::SeekTo(position) => self.seek(position, cx),
            Press::Stop => self.close(cx),
            Press::Next => self.play_next(cx),
            Press::Previous => self.go_back(cx),
        }
    }
}

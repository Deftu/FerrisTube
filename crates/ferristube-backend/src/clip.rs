use std::sync::{Arc, Mutex, PoisonError, Weak};

use anyhow::Result;
use ferristube_gpui_sys::{Picture, PictureSource};
use ferristube_innertube::{AudioFormat, PlayState, Player, Report, Reports};
use ferristube_player::{Location, Options, Phase, Playback};

use crate::backend::Backend;
use crate::live_source::Track;
use crate::screen::{Loaded, Screen, normalization};

// One Short that is loaded. It counts as watched only between `enter` and `leave`.
pub struct Clip {
    pub picture: Arc<ClipPicture>,
    pub player: Arc<Player>,
    pub audio: AudioFormat,
    pub is_hdr: bool,
    reports: Option<Reports>,
}

pub struct ClipPicture {
    screen: Arc<Screen>,
    // The Short after this one, which can only decode once it knows the graphics card.
    next: Mutex<Weak<Screen>>,
}

impl PictureSource for ClipPicture {
    fn picture(&self, adapter: i64) -> Option<Picture> {
        let next = self.next.lock().unwrap_or_else(PoisonError::into_inner).upgrade();
        if let Some(next) = next {
            next.playback.prepare_for(adapter);
        }
        self.screen.picture(adapter)
    }
}

impl Clip {
    pub fn open(loaded: &Loaded, volume: f32, speed: f64, backend: &Backend) -> Result<Self> {
        let loudness_db = loaded.audio.loudness_db;
        let is_hdr = loaded.video.is_hdr;
        let options = Options { start: 0.0, playing: false, gain: volume * normalization(loudness_db), speed };
        let screen = loaded.open(backend, &options, None)?;
        let picture = Arc::new(ClipPicture { screen, next: Mutex::default() });
        Ok(Self {
            picture,
            player: Arc::new(loaded.player.clone()),
            audio: loaded.audio.clone(),
            is_hdr,
            reports: None,
        })
    }

    pub fn playback(&self) -> &Playback {
        &self.picture.screen.playback
    }

    pub fn title(&self) -> &str {
        &self.player.title
    }

    pub fn duration(&self) -> f64 {
        Some(self.playback().status().duration).filter(|&duration| duration > 0.0).unwrap_or(self.player.duration)
    }

    pub fn has_picture(&self) -> bool {
        self.playback().stats().width > 0 && !self.playback().is_picture_pending()
    }

    pub fn set_volume(&self, volume: f32) {
        self.playback().set_gain(volume * normalization(self.audio.loudness_db));
    }

    pub fn set_audio(&mut self, stream: Location, audio: AudioFormat, volume: f32) {
        self.playback().set_audio(stream);
        self.audio = audio;
        self.set_volume(volume);
    }

    pub fn set_video(&self, track: Track) -> Result<()> {
        self.picture.screen.set_video(track)
    }

    pub fn set_next(&self, next: &Self) {
        *self.picture.next.lock().unwrap_or_else(PoisonError::into_inner) = Arc::downgrade(&next.picture.screen);
    }

    // After another device has gone on with it, this is a new view.
    pub fn play(&mut self) {
        if self.reports.is_none() {
            self.reports = Some(Reports::new(&self.player));
        }
        self.playback().play();
    }

    pub fn enter(&mut self) {
        self.reports = Some(Reports::new(&self.player));
        // The first picture is there for the next frame, not for the one after it.
        self.playback().poll();
    }

    pub fn leave(&mut self, speed: f64, backend: &Backend) {
        let status = self.playback().status();
        self.playback().pause();
        if let Some(mut reports) = self.reports.take() {
            if status.phase == Phase::Playing {
                send(reports.update(status.position, speed, PlayState::Playing), backend);
            }
            if let Some(report) = reports.finish() {
                let youtube = backend.youtube.clone();
                backend.finish(async move { youtube.report(report).await });
            }
        }
    }

    pub fn report(&mut self, speed: f64, backend: &Backend) {
        let status = self.playback().status();
        let state = match status.phase {
            // It goes on from the start.
            Phase::Playing | Phase::Ended => PlayState::Playing,
            Phase::Paused | Phase::Buffering => PlayState::Paused,
        };
        if let Some(reports) = &mut self.reports {
            send(reports.update(status.position, speed, state), backend);
        }
    }

    pub fn start_over(&mut self, speed: f64, backend: &Backend) {
        self.report(speed, backend);
        if let Some(reports) = &mut self.reports {
            send(reports.start_over(), backend);
        }
        self.playback().seek(0.0);
        self.playback().play();
    }
}

impl Drop for Clip {
    // The window's last picture can keep the playback alive.
    fn drop(&mut self) {
        self.playback().stop();
    }
}

fn send(reports: impl IntoIterator<Item = Report>, backend: &Backend) {
    for report in reports {
        let youtube = backend.youtube.clone();
        backend.forget(async move { youtube.report(report).await });
    }
}

use ferristube_link::{Phase, Playback};
use gpui::{App, SharedString};

use super::Cover;
use crate::devices::{Devices, Target};

// What a page says about its video.
pub enum OnAir<'a> {
    // Nothing that anyone could play or pause.
    Nothing,
    Loading { is_playing: bool },
    Video(Airing<'a>),
}

pub struct Airing<'a> {
    pub video_id: &'a str,
    // As the video itself has it, which not everybody may read.
    pub title: &'a str,
    // One plays before the video goes on.
    pub is_ad: bool,
    pub is_live: bool,
    // Also while it waits for the network.
    pub is_playing: bool,
    pub is_heard: bool,
    // In seconds.
    pub position: f64,
    // Nothing for a live stream, and for an ad.
    pub length: Option<f64>,
    pub speed: f64,
    pub can_seek: bool,
    pub has_next: bool,
    pub has_previous: bool,
}

impl<'a> Airing<'a> {
    // What another device plays. Whether it has more videos is only known there.
    pub fn there(playback: &'a Playback) -> Self {
        let is_playing = playback.phase.is_active();
        let is_ad = playback.phase == Phase::Ad;
        let length = playback.length.filter(|_| !is_ad).map(|length| length.as_secs_f64());
        Self {
            video_id: playback.video.id.as_str(),
            title: "",
            is_ad,
            is_live: playback.length.is_none(),
            is_playing,
            is_heard: is_playing,
            position: playback.position_now().as_secs_f64(),
            length,
            speed: f64::from(playback.speed),
            can_seek: length.is_some(),
            has_next: true,
            has_previous: true,
        }
    }
}

impl Words {
    pub fn there(target: Target, playback: &Playback, cx: &App) -> Self {
        let devices = Devices::of(cx).read(cx);
        let place = format!("Playing on {}", devices.name_of(target, cx)).into();
        match devices.shown(playback, cx) {
            Some((title, _)) => {
                let cover = playback.download.is_none().then(|| Cover::of(false, cx)).flatten();
                Self { title, channel: Some(place), cover }
            }
            None => Self { title: place, channel: None, cover: None },
        }
    }
}

// What others may read and see of it.
#[derive(Clone, PartialEq)]
pub struct Words {
    pub title: SharedString,
    pub channel: Option<SharedString>,
    pub cover: Option<Cover>,
}

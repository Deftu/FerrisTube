use std::time::Duration;

use ferristube_innertube::{Player, VideoFormat};
use ferristube_link::{CaptionId, Captions, Phase as SharedPhase, Playback};
use ferristube_player::{Phase, Status};

// What came with a video from another device and has to wait until it has loaded.
#[derive(Default)]
pub struct Wishes {
    // None inside is for no captions.
    pub captions: Option<Option<Captions>>,
    pub height: Option<u16>,
}

impl Wishes {
    pub fn of(playback: &Playback) -> Self {
        Self { captions: Some(playback.captions.clone()), height: playback.quality }
    }
}

pub fn shared_phase(status: &Status) -> SharedPhase {
    if status.error.is_some() {
        return SharedPhase::Failed;
    }
    match status.phase {
        Phase::Playing => SharedPhase::Playing,
        Phase::Paused => SharedPhase::Paused,
        Phase::Buffering => SharedPhase::Buffering,
        Phase::Ended => SharedPhase::Ended,
    }
}

// Nothing if the others couldn't understand it.
pub fn shared_captions(track: &str, translated_to: Option<&str>) -> Option<Captions> {
    let translated_to = match translated_to {
        Some(code) => Some(CaptionId::new(code)?),
        None => None,
    };
    Some(Captions { track: CaptionId::new(track)?, translated_to })
}

// The label of the quality with that height, or nothing for "Auto".
pub fn for_quality(player: &Player, height: Option<u16>) -> Option<String> {
    let format = height.and_then(|height| VideoFormat::best_for(&player.videos, height.into()));
    format.map(|format| format.label.clone())
}

// Where to go on. A place of exactly 0 stands for none, for which this device would take its own.
pub fn start_of(playback: &Playback) -> f64 {
    playback.length.map_or(0.0, |_| playback.position.as_secs_f64().max(0.001))
}

pub fn seconds(seconds: f64) -> Duration {
    Duration::try_from_secs_f64(seconds).unwrap_or_default()
}

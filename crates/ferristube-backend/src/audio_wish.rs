use std::sync::Arc;

use ferristube_innertube::{AudioFormat, AudioTaste, AudioTrack, Player};

// What decides which sound a video starts with.
#[derive(Clone, Debug, Default)]
pub struct AudioWish {
    pub taste: AudioTaste,
    pub prefers_original: bool,
    // The id of a track that was picked by hand.
    pub track: Option<Arc<str>>,
}

impl AudioWish {
    pub fn choose<'a>(&self, player: &'a Player) -> Option<&'a AudioFormat> {
        let tracks = &player.audio_tracks;
        let default = tracks.iter().find(|track| track.is_default);
        let is_dubbed = default.is_some_and(|track| track.is_auto_dubbed);
        let original = tracks.iter().find(|track| self.prefers_original && is_dubbed && track.is_original);
        let picked = tracks.iter().find(|track| self.track.as_ref() == Some(&track.id));
        let of_track = |track: &AudioTrack| AudioFormat::best_of_track(&player.audios, &track.id, self.taste);
        let track = picked.or(original).or(default);
        track.and_then(of_track).or_else(|| AudioFormat::best(&player.audios, self.taste))
    }
}

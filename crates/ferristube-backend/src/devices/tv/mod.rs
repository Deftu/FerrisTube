mod audience;
mod keys;
mod words;

use std::sync::Arc;
use std::time::{Duration, Instant};

use anyhow::Result;
use ferristube_cast::{Cast, Event, Finder, Settings, Start};
use ferristube_link::{Phase, Playback, Queue, Store};
use tokio::sync::mpsc::Receiver;

pub use self::audience::{Answers, LeftOut, Sent, Verdict, ask_audience, judge_one, part_of};
pub use self::keys::Keys;
pub use self::words::{PLAY_ON_TV, UNLISTED, UNLISTED_TITLE, about_left_out, explain, refusal};
use crate::backend::Backend;

const LOUNGE: &str = "https://www.youtube.com/api/lounge/";
// What a TV shows while this app is connected. The name of the device is nobody's business there.
const NAME: &str = "FerrisTube";

// Without a finder, only TVs that are linked by a code can be reached.
pub fn start_cast(
    backend: &Backend,
    store: Arc<dyn Store>,
    finders: Vec<Arc<dyn Finder>>,
) -> impl Future<Output = Result<(Cast, Receiver<Event>)>> + use<> {
    let settings = Settings {
        name: NAME.into(),
        client: backend.youtube.client().clone(),
        lounge: LOUNGE.parse().expect("the address is a constant"),
        finders,
    };
    backend.run(async move { Cast::start(store, settings).await })
}

// Goes on there with what has stopped here. Everything in the queue has to be allowed there.
pub fn start_from(playback: &Playback, queue: Queue) -> Start {
    let is_over = playback.phase == Phase::Ended;
    Start {
        video: playback.video.id,
        position: if is_over { Duration::ZERO } else { playback.position_now() },
        queue,
        speed: playback.speed,
        captions: playback.captions.as_ref().map(|captions| match &captions.translated_to {
            Some(language) => language.as_str().to_owned(),
            None => language_of(captions.track.as_str()).to_owned(),
        }),
    }
}

// Goes on here with what the TV has stopped. Of a live stream, TVs count from a moment that nobody here knows, so it goes
// on where it is now.
pub fn taken_from(playback: &Playback) -> Playback {
    let position = playback.length.map_or(Duration::ZERO, |_| playback.position_now());
    Playback { position, at: Instant::now(), ..playback.clone() }
}

// YouTube's tracks are called like ".en" or "a.en", with the language last.
fn language_of(track: &str) -> &str {
    track.split_once('.').map_or(track, |(_, language)| language)
}

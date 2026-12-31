//! Simple rules for what plays. Shows how to decide about something before it plays, and how to control what plays now.

use std::cell::Cell;

use exports::ferristube::extension::events::Guest;
use exports::ferristube::extension::playback_hooks::Guest as PlaybackHooks;
use ferristube::extension::types::{Decision, Event, Setting, Upcoming, Verdict, Video};
use ferristube::extension::{control, log, playing, settings};

wit_bindgen::generate!({ path: "../template/wit", world: "extension-with-playback" });

// The position comes about once a second. A larger step is a jump, which passes no chapter.
const STEP: f64 = 3.0;

thread_local! {
    static LAST: Cell<f64> = const { Cell::new(0.0) };
}

struct PlaybackRules;

export!(PlaybackRules);

impl Guest for PlaybackRules {
    fn start() {}

    fn handle(event: Event) {
        if let Event::PositionChanged(position) = event {
            let last = LAST.replace(position);
            if is_on("chapters") {
                pause_after_chapter(last, position);
            }
        }
    }
}

impl PlaybackHooks for PlaybackRules {
    fn before_play(upcoming: Upcoming) -> Decision {
        let is_too_short = is_too_short(&upcoming.video);
        Decision {
            verdict: if is_too_short { Verdict::Skip } else { Verdict::Play },
            start: None,
            is_muted: !upcoming.video.is_advert && is_on("muted"),
        }
    }
}

// Pauses at the end of each chapter.
fn pause_after_chapter(last: f64, position: f64) {
    let is_passed = |start: f64| start > 0.0 && last < start && start <= position;
    let has_ended = position - last < STEP && playing::chapters().iter().any(|chapter| is_passed(chapter.start));
    if has_ended && let Err(refusal) = control::pause() {
        log::write(&format!("The video wasn't paused: {refusal:?}"));
    }
}

// Only a video with a known length can be too short.
fn is_too_short(video: &Video) -> bool {
    let Some(Setting::Number(shortest)) = settings::get("shortest") else { return false };
    !video.is_advert && video.length.is_some_and(|length| length < shortest)
}

fn is_on(id: &str) -> bool {
    matches!(settings::get(id), Some(Setting::Switch(true)))
}

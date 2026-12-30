//! Reminds you to take a break. Shows a card that looks different on the video and beside it, a progress bar, and how to
//! measure time with nothing but events.

use std::cell::Cell;

use exports::ferristube::extension::events::Guest;
use ferristube::extension::types::{
    Action, Button, Card, Event, Look, Part, Progress, Setting, State, Text, TextStyle,
};
use ferristube::extension::{cards, clock, log, playing, settings, store};

wit_bindgen::generate!({ path: "../template/wit", world: "extension" });

const CARD: &str = "break";
const RESET: &str = "reset";
// In the store: the seconds since the last break, and when they were counted last.
const WATCHED: &str = "watched";
const COUNTED: &str = "counted";
// A longer gap between two events means that nothing played.
const GAP: u64 = 5;
// Whoever didn't watch for this long has had a break.
const BREAK: u64 = 5 * 60;

// The same two numbers. They change every second, and the store only gets them once a minute.
thread_local! {
    static COUNT: Cell<(u64, u64)> = const { Cell::new((0, 0)) };
}

struct BreakReminder;

export!(BreakReminder);

impl Guest for BreakReminder {
    fn start() {
        COUNT.set((number(WATCHED), number(COUNTED)));
        show();
    }

    fn handle(event: Event) {
        match event {
            // Comes about once a second while a video plays, so it can stand in for a timer.
            Event::PositionChanged(_) => count(),
            Event::Pressed(press) if press.text == RESET => {
                keep(0, clock::now());
                show();
            }
            Event::SettingsChanged => show(),
            _ => {}
        }
    }
}

fn count() {
    // A jump sends the event too, also while the video is paused.
    if playing::now().is_none_or(|now| now.state != State::Playing) {
        return;
    }
    let now = clock::now();
    let (before, counted) = COUNT.get();
    let watched = match now.saturating_sub(counted) {
        gap @ 0..=GAP => before + gap,
        BREAK.. => 0,
        _ => before,
    };
    if watched / 60 == before / 60 {
        COUNT.set((watched, now));
    } else {
        keep(watched, now);
        show();
    }
}

fn show() {
    let (watched, _) = COUNT.get();
    let limit = match settings::get("minutes") {
        Some(Setting::Number(minutes)) => minutes as u64 * 60,
        _ => 45 * 60,
    };
    let is_due = watched >= limit;
    let text = |text: String, style| Part::Text(Text { text, style });
    let button = Part::Button(Button { label: "Start again".to_owned(), action: Action::Tell(RESET.to_owned()) });

    let label = format!("{} of {} minutes", watched / 60, limit / 60);
    let share = watched as f64 / limit as f64;
    let mut beside = vec![Part::Progress(Progress { label, value: Some(share) })];
    if is_due {
        beside.push(button.clone());
    }
    let title = if is_due { "Time for a break" } else { "Next break" };
    let mut looks = vec![Look::Beside(beside)];
    // Without this look, the card isn't there for people who have it on the video. It only comes when it's needed.
    if is_due {
        let minutes = text(format!("You've watched for {} minutes.", watched / 60), TextStyle::Normal);
        looks.push(Look::Corner(vec![minutes, button]));
    }
    let card = Card { id: CARD.to_owned(), title: title.to_owned(), looks };
    if let Err(refusal) = cards::show(&card) {
        log::write(&format!("The card wasn't shown: {refusal:?}"));
    }
}

fn number(key: &str) -> u64 {
    store::get(key).and_then(|number| number.parse().ok()).unwrap_or_default()
}

fn keep(watched: u64, now: u64) {
    COUNT.set((watched, now));
    for (key, number) in [(WATCHED, watched), (COUNTED, now)] {
        if let Err(refusal) = store::set(key, &number.to_string()) {
            log::write(&format!("{key} wasn't saved: {refusal:?}"));
        }
    }
}

//! Saves moments of a video. Shows a card with rows, marks on the progress bar, and how to keep data.

use exports::ferristube::extension::events::Guest;
use ferristube::extension::types::{
    Action, Button, Card, Event, Look, Marker, NowPlaying, Part, Press, Row, Setting, Text, TextStyle,
};
use ferristube::extension::{cards, log, markers, playing, settings, store};

wit_bindgen::generate!({ path: "../template/wit", world: "extension" });

const CARD: &str = "bookmarks";
// What the buttons and rows send back. A row that removes something sends the time after the word.
const SAVE: &str = "save";
const EDIT: &str = "edit";
const REMOVE: &str = "remove ";
// Whether pressing a row removes it. Kept in the store, because the extension can be restarted at any time.
const IS_EDITING: &str = "is-editing";

struct Bookmarks;

export!(Bookmarks);

impl Guest for Bookmarks {
    fn start() {}

    fn handle(event: Event) {
        match event {
            Event::Pressed(press) => {
                press_on(&press);
                show();
            }
            Event::PlayingChanged | Event::SettingsChanged => show(),
            // Nothing here changes while the video goes on, so nothing is drawn again.
            Event::PositionChanged(_) | Event::Response(_) => {}
        }
    }
}

fn press_on(press: &Press) {
    let Some(now) = playing::now() else { return };
    let video = &now.video.id;
    let mut times = saved(video);
    match press.text.as_str() {
        SAVE => {
            let time = now.position as u32;
            if !times.contains(&time) {
                times.push(time);
                times.sort_unstable();
            }
            save(video, &times);
        }
        EDIT => {
            if store::get(IS_EDITING).is_some() {
                store::remove(IS_EDITING);
            } else {
                keep(IS_EDITING, "yes");
            }
        }
        text => {
            if let Some(time) = text.strip_prefix(REMOVE) {
                times.retain(|saved| saved.to_string() != time);
                save(video, &times);
            }
        }
    }
}

// One entry of the store for each video: its bookmarks in whole seconds, with commas between them.
fn saved(video: &str) -> Vec<u32> {
    let times = store::get(video).unwrap_or_default();
    times.split(',').filter_map(|time| time.parse().ok()).collect()
}

fn save(video: &str, times: &[u32]) {
    if times.is_empty() {
        store::remove(video);
        store::remove(IS_EDITING);
    } else {
        keep(video, &times.iter().map(u32::to_string).collect::<Vec<_>>().join(","));
    }
}

fn keep(key: &str, value: &str) {
    // The store has room for 1000 keys. Whoever fills it finds out here.
    if let Err(refusal) = store::set(key, value) {
        log::write(&format!("{key} wasn't saved: {refusal:?}"));
    }
}

fn show() {
    // Without a video, FerrisTube hides the card by itself.
    let Some(now) = playing::now() else { return };
    let times = saved(&now.video.id);
    let is_editing = store::get(IS_EDITING).is_some();

    let marks: Vec<_> = times
        .iter()
        .map(|time| Marker { start: f64::from(*time), end: None, label: name(*time), colour: colour() })
        .collect();
    if let Err(refusal) = markers::set(&marks) {
        log::write(&format!("The marks weren't set: {refusal:?}"));
    }
    if let Err(refusal) = cards::show(&card(&now, &times, is_editing)) {
        log::write(&format!("The card wasn't shown: {refusal:?}"));
    }
}

fn card(now: &NowPlaying, times: &[u32], is_editing: bool) -> Card {
    let button = |label: &str, text: &str| {
        Part::Button(Button { label: label.to_owned(), action: Action::Tell(text.to_owned()) })
    };
    let quiet = |text: &str| Part::Text(Text { text: text.to_owned(), style: TextStyle::Quiet });
    let row = |time: &u32| Row {
        title: name(*time),
        detail: Some(if is_editing { "Remove".to_owned() } else { clock(*time) }),
        action: Some(if is_editing { Action::Tell(format!("{REMOVE}{time}")) } else { Action::GoTo(f64::from(*time)) }),
        is_current: false,
    };

    let mut parts = Vec::new();
    if now.video.is_live {
        parts.push(quiet("Bookmarks don't work in live streams."));
    } else {
        parts.push(button("Save this moment", SAVE));
        if times.is_empty() {
            parts.push(quiet("Nothing saved in this video yet."));
        } else {
            parts.push(Part::Rows(times.iter().map(row).collect()));
            parts.push(button(if is_editing { "Done" } else { "Remove some" }, EDIT));
        }
    }
    Card { id: CARD.to_owned(), title: "Bookmarks".to_owned(), looks: vec![Look::Beside(parts)] }
}

// The chapter that a moment is in, or only the time if the video has no chapters.
fn name(time: u32) -> String {
    let chapters = playing::chapters();
    let chapter = chapters.iter().rev().find(|chapter| chapter.start <= f64::from(time));
    chapter.map_or_else(|| format!("At {}", clock(time)), |chapter| chapter.title.clone())
}

// The settings give the id of a choice. What it stands for is up to the extension.
fn colour() -> u32 {
    match settings::get("color") {
        Some(Setting::Text(color)) if color == "blue" => 0x4dd0e1,
        Some(Setting::Text(color)) if color == "green" => 0x81c784,
        _ => 0xffb74d,
    }
}

fn clock(time: u32) -> String {
    let (hours, minutes, seconds) = (time / 3600, time / 60 % 60, time % 60);
    if hours > 0 { format!("{hours}:{minutes:02}:{seconds:02}") } else { format!("{minutes}:{seconds:02}") }
}

//! Finds words in the captions of a video. Shows how to load captions, read a list from the settings, and mark spans.

use exports::ferristube::extension::events::Guest;
use ferristube::extension::types::{Action, Caption, Card, Event, Look, Marker, Part, Row, Setting, Text, TextStyle};
use ferristube::extension::{cards, log, markers, playing, settings};

wit_bindgen::generate!({ path: "../template/wit", world: "extension" });

const CARD: &str = "found";
// A card takes 500 rows and the progress bar 200 marks. Nobody reads that many.
const MOST: usize = 100;

struct CaptionFinder;

export!(CaptionFinder);

impl Guest for CaptionFinder {
    fn start() {}

    fn handle(event: Event) {
        // The captions come with `PlayingChanged`, some time after the first question for them.
        if let Event::PlayingChanged | Event::SettingsChanged = event {
            show();
        }
    }
}

fn show() {
    if playing::now().is_none() {
        return;
    }
    let words = words();
    let (parts, found) = if words.is_empty() {
        (vec![quiet("Add the words you're looking for in the settings of this extension.")], Vec::new())
    } else {
        match playing::captions() {
            None => (vec![quiet("Loading the captions")], Vec::new()),
            Some(captions) if captions.is_empty() => (vec![quiet("This video has no captions.")], Vec::new()),
            Some(captions) => {
                let found = find(captions, &words);
                (vec![rows(&found)], found)
            }
        }
    };

    let marks: Vec<_> = found
        .iter()
        .map(|caption| Marker {
            start: caption.start,
            end: Some(caption.end),
            label: caption.text.clone(),
            colour: 0xba68c8,
        })
        .collect();
    if let Err(refusal) = markers::set(&marks) {
        log::write(&format!("The marks weren't set: {refusal:?}"));
    }
    let card = Card { id: CARD.to_owned(), title: "In the captions".to_owned(), looks: vec![Look::Beside(parts)] };
    if let Err(refusal) = cards::show(&card) {
        log::write(&format!("The card wasn't shown: {refusal:?}"));
    }
}

fn words() -> Vec<String> {
    let Some(Setting::Words(words)) = settings::get("words") else { return Vec::new() };
    words.iter().map(|word| word.to_lowercase()).collect()
}

fn find(captions: Vec<Caption>, words: &[String]) -> Vec<Caption> {
    let is_wanted = |caption: &Caption| {
        let text = caption.text.to_lowercase();
        words.iter().any(|word| text.contains(word.as_str()))
    };
    captions
        .into_iter()
        .filter(is_wanted)
        .take(MOST)
        .map(|mut caption| {
            // A label can have 200 characters. FerrisTube refuses a longer one instead of cutting it.
            caption.text = caption.text.chars().take(150).collect();
            caption
        })
        .collect()
}

fn rows(found: &[Caption]) -> Part {
    if found.is_empty() {
        return quiet("Nobody says any of your words here.");
    }
    let row = |caption: &Caption| Row {
        title: caption.text.clone(),
        detail: Some(clock(caption.start as u32)),
        action: Some(Action::GoTo(caption.start)),
        is_current: false,
    };
    Part::Rows(found.iter().map(row).collect())
}

fn quiet(text: &str) -> Part {
    Part::Text(Text { text: text.to_owned(), style: TextStyle::Quiet })
}

fn clock(time: u32) -> String {
    let (hours, minutes, seconds) = (time / 3600, time / 60 % 60, time % 60);
    if hours > 0 { format!("{hours}:{minutes:02}:{seconds:02}") } else { format!("{minutes}:{seconds:02}") }
}

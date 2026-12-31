//! Lists the slides of a talk while it plays. Shows how to see parts of the video, and how to tell a new slide from a
//! person who walks in front of it.

use std::cell::RefCell;

use exports::ferristube::extension::events::Guest;
use exports::ferristube::extension::picture_hooks::Guest as PictureGuest;
use ferristube::extension::picture::{Availability, CutOut, WatchedArea};
use ferristube::extension::types::{Action, Area, Card, Event, Look, Marker, Part, Row, Text, TextStyle};
use ferristube::extension::{cards, log, markers, picture, playing};

wit_bindgen::generate!({ path: "../template/wit", world: "extension-with-picture" });

const CARD: &str = "slides";
// Small is enough to tell two slides apart, and quick to compare.
const COLUMNS: u32 = 64;
const ROWS: u32 = 36;
// The sides often show the speaker.
const MIDDLE: Area = Area { x: 0.1, y: 0.1, width: 0.8, height: 0.8 };
// How far apart a color has to be, of 255, for its pixel to count as another one.
const APART: u8 = 32;
// How many of the pixels have to be others, in percent. Somebody who moves changes fewer.
const SHARE: usize = 20;
// Two slides are at least this many seconds apart. The same one is found again after a jump.
const GAP: f64 = 2.0;
// The progress bar takes 200 marks.
const MOST: usize = 200;

#[derive(Default)]
struct Talk {
    video: Option<String>,
    // The last slide, to compare the next picture with.
    slide: Vec<u8>,
    // When each one came, in order.
    times: Vec<f64>,
}

thread_local! {
    static TALK: RefCell<Talk> = RefCell::default();
}

struct SlideFinder;

export!(SlideFinder);

impl Guest for SlideFinder {
    fn start() {
        let middle = WatchedArea {
            id: 0,
            area: MIDDLE,
            columns: COLUMNS,
            rows: ROWS,
            threshold: 24.0,
            pause: 1.0,
            // Many slides fade in. The second cut-out has all of it.
            again: Some(0.8),
        };
        // This goes for every video from now on.
        if let Err(refusal) = picture::watch(&[middle]) {
            log::write(&format!("The video can't be watched: {refusal:?}"));
        }
    }

    fn handle(event: Event) {
        if let Event::PlayingChanged = event {
            let video = playing::now().map(|now| now.video.id);
            TALK.with_borrow_mut(|talk| {
                if talk.video != video {
                    *talk = Talk { video, ..Talk::default() };
                }
            });
            show();
        }
    }
}

impl PictureGuest for SlideFinder {
    fn see(cut_out: CutOut, pixels: Vec<u8>) {
        if TALK.with_borrow_mut(|talk| talk.look(cut_out.time, pixels)) {
            show();
        }
    }
}

impl Talk {
    // Whether there is one more slide in the list.
    fn look(&mut self, time: f64, pixels: Vec<u8>) -> bool {
        if !is_other(&self.slide, &pixels) {
            return false;
        }
        self.slide = pixels;
        let place = self.times.partition_point(|&known| known < time);
        let is_known = self.times.iter().any(|known| (known - time).abs() < GAP);
        if is_known || self.times.len() == MOST {
            return false;
        }
        self.times.insert(place, time);
        true
    }
}

fn is_other(old: &[u8], new: &[u8]) -> bool {
    let is_apart = |(old, new): (&[u8; 3], &[u8; 3])| old.iter().zip(new).any(|(old, new)| old.abs_diff(*new) > APART);
    // Each pixel is red, green and blue.
    let (old_pixels, new_pixels) = (old.as_chunks::<3>().0, new.as_chunks::<3>().0);
    let others = old_pixels.iter().zip(new_pixels).filter(|pixels| is_apart(*pixels)).count();
    old.is_empty() || others * 100 >= SHARE * (COLUMNS * ROWS) as usize
}

fn show() {
    if playing::now().is_none() {
        return;
    }
    let times = TALK.with_borrow(|talk| talk.times.clone());
    let part = match picture::now() {
        Availability::Unsupported => quiet("FerrisTube can't show the video to extensions on this computer yet."),
        Availability::Nothing => quiet("Extensions can't see this video."),
        Availability::Ready if times.is_empty() => quiet("The slides show up here while the talk plays."),
        Availability::Ready => Part::Rows(times.iter().enumerate().map(row).collect()),
    };
    let marks: Vec<_> = times
        .iter()
        .enumerate()
        .map(|(index, &start)| Marker { start, end: None, label: name(index), colour: 0x4dd0e1 })
        .collect();
    if let Err(refusal) = markers::set(&marks) {
        log::write(&format!("The marks weren't set: {refusal:?}"));
    }
    let card = Card { id: CARD.to_owned(), title: "Slides".to_owned(), looks: vec![Look::Beside(vec![part])] };
    if let Err(refusal) = cards::show(&card) {
        log::write(&format!("The card wasn't shown: {refusal:?}"));
    }
}

fn row((index, &time): (usize, &f64)) -> Row {
    let seconds = time as u64;
    let detail = Some(format!("{}:{:02}", seconds / 60, seconds % 60));
    Row { title: name(index), detail, action: Some(Action::GoTo(time)), is_current: false }
}

fn name(index: usize) -> String {
    format!("Slide {}", index + 1)
}

fn quiet(text: &str) -> Part {
    Part::Text(Text { text: text.to_owned(), style: TextStyle::Quiet })
}

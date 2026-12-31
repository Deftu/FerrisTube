# Recipes

Each recipe is one file in [`examples/extensions/recipes`](https://github.com/Deftu/FerrisTube/tree/main/examples/extensions/recipes), an extension that uses all of them. To use one, copy its file into your `src` folder, add a `mod` line for it to `lib.rs` and call its functions where the text says.

## Do something once for each video

`playing-changed` also arrives when someone pauses or when chapters load. This code remembers the ID of the last video, so `is_new` only returns `true` the first time.

<!-- from examples/extensions/recipes/src/new_video.rs -->
```rust
use std::cell::RefCell;

use crate::ferristube::extension::playing;

thread_local! {
    static LAST: RefCell<Option<String>> = const { RefCell::new(None) };
}

// Whether another video plays than the last time that this was asked.
pub fn is_new() -> bool {
    let video = playing::now().map(|now| now.video.id);
    let last = LAST.replace(video.clone());
    video.is_some() && video != last
}
```

```rust
Event::PlayingChanged => {
    if new_video::is_new() {
        // Once for each video.
    }
}
```

## Find out why it crashed

Rust knows where your code panicked, but by default the message isn't shown anywhere. This code writes it to the log. It also saves it in the store, because the log is empty after FerrisTube turns the extension off.

<!-- from examples/extensions/recipes/src/last_words.rs -->
```rust
use std::panic::set_hook;

use crate::ferristube::extension::{log, store};

const KEY: &str = "last-words";

// Call it first in `start`.
pub fn remember_panics() {
    if let Some(words) = store::get(KEY) {
        log::write(&format!("Before the restart: {words}"));
        store::remove(KEY);
    }
    set_hook(Box::new(|panic| {
        let words = panic.to_string();
        log::write(&words);
        // The log goes away when FerrisTube turns the extension off. The store stays.
        let _ = store::set(KEY, &words);
    }));
}
```

Call `last_words::remember_panics()` at the top of `start`. The log then shows the file and the line:

```text
panicked at src\lib.rs:37:112:
index out of bounds: the len is 0 but the index is 3
```

If FerrisTube has turned your extension off, turn it on again and open the log. The message from the last crash is at the top, after "Before the restart:".

## Notice when a corner of the video changes

This code watches the upper left corner and logs its brightness whenever it changes. The manifest needs `"playing": true` and `"picture": true`. [Seeing parts of the video](events.md#seeing-parts-of-the-video) explains the numbers.

<!-- from examples/extensions/recipes/src/corner.rs -->
```rust
use crate::ferristube::extension::picture::{Cause, CutOut, WatchedArea};
use crate::ferristube::extension::types::Area;
use crate::ferristube::extension::{log, picture};

const CORNER: u32 = 1;

// The upper left corner, a tenth of the picture each way.
pub fn watch() {
    let corner = WatchedArea {
        id: CORNER,
        area: Area { x: 0.0, y: 0.0, width: 0.1, height: 0.1 },
        columns: 16,
        rows: 9,
        threshold: 24.0,
        pause: 1.0,
        again: None,
    };
    if let Err(refusal) = picture::watch(&[corner]) {
        log::write(&format!("The corner can't be watched: {refusal:?}"));
    }
}

pub fn see(cut_out: CutOut, pixels: &[u8]) {
    if cut_out.id != CORNER || cut_out.cause == Cause::First {
        return;
    }
    // Red, green and blue of each pixel, one after the other.
    let sum: usize = pixels.iter().copied().map(usize::from).sum();
    let brightness = sum / pixels.len().max(1);
    log::write(&format!("At {:.1} s, the corner changed. Its brightness is {brightness} of 255.", cut_out.time));
}
```

Call `corner::watch()` once, in `start`. Cut-outs arrive in a separate function, so `lib.rs` needs a different world and one more `impl`. Replace `MyExtension` with the name of your own type:

```rust
use exports::ferristube::extension::picture_hooks::Guest as PictureGuest;
use ferristube::extension::picture::CutOut;

wit_bindgen::generate!({ path: "wit", world: "extension-with-picture" });

impl PictureGuest for MyExtension {
    fn see(cut_out: CutOut, pixels: Vec<u8>) {
        corner::see(cut_out, &pixels);
    }
}
```

## A spot that follows something

This code follows a ferry that comes toward the camera, from 1:44 to 2:48 in the video. The spot gets bigger along with it. Call `spot::place()` on every `playing-changed`. Your extension needs `"playing": true` and `"slots": ["video"]`.

<!-- from examples/extensions/recipes/src/spot.rs -->
```rust
use crate::ferristube::extension::types::{Area, Part, Spot, Text, TextStyle, Waypoint};
use crate::ferristube::extension::{log, spots};

pub fn place() {
    let at = |time: f64, x: f64, y: f64, width: f64, height: f64| {
        let area = Area { x, y, width, height };
        Waypoint { time, area }
    };
    let text = "It's a cable ferry. It pulls itself across the water along a cable.".to_owned();
    let ferry = Spot {
        id: "ferry".to_owned(),
        title: "The ferry".to_owned(),
        parts: vec![Part::Text(Text { text, style: TextStyle::Normal })],
        // The whole path at once. FerrisTube moves and resizes the spot evenly from each place to the next.
        path: vec![
            at(104.0, 0.595, 0.425, 0.115, 0.155),
            at(120.0, 0.535, 0.41, 0.145, 0.19),
            at(136.0, 0.47, 0.395, 0.195, 0.225),
            at(152.0, 0.375, 0.36, 0.25, 0.3),
            at(168.0, 0.21, 0.325, 0.375, 0.36),
        ],
    };
    if let Err(refusal) = spots::set(&[ferry]) {
        log::write(&format!("The spot wasn't placed: {refusal:?}"));
    }
}
```

To find the numbers for your own video, pause it and measure how far the object is from the left and top edges of the picture. Divide those by the picture's width and height. If the object changes speed, add more places.

## Ask a website

This code asks a website for notes about the video, reads the JSON it returns and shows a row for each note. Add these to `Cargo.toml`:

```toml
serde = { version = "1", features = ["derive"] }
serde_json = "1"
```

Add the site to your permissions: `"sites": ["api.example.org"]`. That address is made up, so replace it here and in the code.

<!-- from examples/extensions/recipes/src/notes.rs -->
```rust
use std::cell::Cell;

use serde::Deserialize;

use crate::ferristube::extension::types::{Action, Card, Look, Method, Part, Request, Response, Row, Setting};
use crate::ferristube::extension::{cards, log, playing, settings, web};

#[derive(Deserialize)]
struct Note {
    time: f64,
    text: String,
}

thread_local! {
    // The number of the last request. Answers to older ones are about another video.
    static WAITING: Cell<Option<u32>> = const { Cell::new(None) };
}

pub fn ask() {
    cards::hide("notes");
    let Some(now) = playing::now() else { return };
    let mut headers = vec![("accept".to_owned(), "application/json".to_owned())];
    // Nothing until the person has typed one in the settings.
    if let Some(Setting::Text(key)) = settings::get("key") {
        headers.push(("authorization".to_owned(), format!("Bearer {key}")));
    }
    let request = Request {
        method: Method::Get,
        address: format!("https://api.example.org/notes/{}", now.video.id),
        headers,
        body: Vec::new(),
    };
    match web::send(&request) {
        Ok(number) => WAITING.set(Some(number)),
        Err(refusal) => log::write(&format!("The notes weren't asked for: {refusal:?}")),
    }
}

pub fn receive(response: Response) {
    if WAITING.get() != Some(response.request) {
        return;
    }
    WAITING.set(None);
    let notes: Vec<Note> = match response.outcome {
        Ok(answer) if answer.status == 200 => match serde_json::from_slice(&answer.body) {
            Ok(notes) => notes,
            Err(error) => return log::write(&format!("The notes make no sense: {error}")),
        },
        Ok(answer) => return log::write(&format!("The site answered with {}", answer.status)),
        Err(problem) => return log::write(&format!("No answer: {problem:?}")),
    };
    let row = |note: Note| Row {
        title: note.text,
        detail: Some(format!("{} s", note.time)),
        action: Some(Action::GoTo(note.time)),
        is_current: false,
    };
    let rows = Part::Rows(notes.into_iter().map(row).collect());
    let card = Card { id: "notes".to_owned(), title: "Notes".to_owned(), looks: vec![Look::Beside(vec![rows])] };
    if let Err(refusal) = cards::show(&card) {
        log::write(&format!("The notes weren't shown: {refusal:?}"));
    }
}
```

Call `notes::ask()` once for each video, and `notes::receive(response)` when you get `response`.

### With a key

Many sites require a key. The code above already sends one if it's set. To let users enter it, add this option:

```json
{
  "id": "key",
  "name": "Key",
  "description": "The recipe sends it along with each request for notes.",
  "kind": { "secret": { "label": "Get a key", "address": "https://example.org/keys" } }
}
```

Call `notes::ask()` on `settings-changed` too, so that the notes appear as soon as someone adds the key.

## Show a picture

A picture can be part of your extension or come from a website. This code shows a built-in one first and replaces it when the one from the website arrives.

<!-- from examples/extensions/recipes/src/picture.rs -->
```rust
use std::cell::Cell;

use crate::ferristube::extension::types::{Action, Button, Card, Look, Method, Part, Picture, Request, Response};
use crate::ferristube::extension::{cards, log, web};

// A picture that comes with the extension. It counts toward the 4 MB of code.
const OWN: &[u8] = include_bytes!("../package/icon.png");

thread_local! {
    static WAITING: Cell<Option<u32>> = const { Cell::new(None) };
}

pub fn ask() {
    show(OWN.to_vec(), "An open book");
    let address = "https://api.example.org/picture.png".to_owned();
    let request = Request { method: Method::Get, address, headers: Vec::new(), body: Vec::new() };
    WAITING.set(web::send(&request).ok());
}

pub fn receive(response: &Response) {
    if WAITING.get() != Some(response.request) {
        return;
    }
    match &response.outcome {
        Ok(answer) if answer.status == 200 => show(answer.body.clone(), "The ferry"),
        outcome => log::write(&format!("The picture didn't come: {:?}", outcome.as_ref().map(|it| it.status))),
    }
}

fn show(data: Vec<u8>, description: &str) {
    let picture = Part::Picture(Picture { data, description: description.to_owned() });
    let surprise = Action::Tell("surprise".to_owned());
    let button = Part::Button(Button { label: "Surprise me".to_owned(), action: surprise });
    let looks = vec![Look::Beside(vec![picture, button])];
    let card = Card { id: "picture".to_owned(), title: "A picture".to_owned(), looks };
    if let Err(refusal) = cards::show(&card) {
        log::write(&format!("The picture wasn't shown: {refusal:?}"));
    }
}
```

A picture can have up to 512 KB, so request a small one. Screen readers use the description.

## Pick something at random

Extensions have no source of random numbers. This code derives them from the clock. They're fine for picking a chapter, but never use them for anything secret.

<!-- from examples/extensions/recipes/src/random.rs -->
```rust
use std::cell::Cell;

use crate::ferristube::extension::{clock, log, playing};

thread_local! {
    static STATE: Cell<u64> = const { Cell::new(0) };
}

// Xorshift: good enough to pick something, and never for a secret.
pub fn below(most: usize) -> usize {
    let mut state = STATE.get();
    if state == 0 {
        state = clock::now() | 1;
    }
    state ^= state << 13;
    state ^= state >> 7;
    state ^= state << 17;
    STATE.set(state);
    (state % most.max(1) as u64) as usize
}

pub fn press(text: &str) {
    let chapters = playing::chapters();
    if text == "surprise" && !chapters.is_empty() {
        log::write(&format!("How about \"{}\"?", chapters[below(chapters.len())].title));
    }
}
```

## Do long work in small steps

An event can take a second at most, and the slower your extension is, the longer it waits for the next one. This code counts the words in the captions a few at a time and shows its progress.

<!-- from examples/extensions/recipes/src/small_steps.rs -->
```rust
use std::cell::RefCell;

use crate::ferristube::extension::types::{Card, Look, Part, Progress};
use crate::ferristube::extension::{cards, log, playing};

// How much one event may do. Choose it so that a step takes a few milliseconds.
const STEP: usize = 5;

#[derive(Default)]
struct Work {
    captions: Option<Vec<playing::Caption>>,
    done: usize,
    words: usize,
}

thread_local! {
    static WORK: RefCell<Work> = RefCell::default();
}

pub fn begin() {
    WORK.take();
}

// Call it for `playing-changed` and `position-changed`. It does one step each time.
pub fn go_on() {
    WORK.with_borrow_mut(|work| {
        if work.captions.is_none() {
            work.captions = playing::captions();
        }
        let Some(captions) = &work.captions else { return };
        if work.done == captions.len() {
            return;
        }
        let end = (work.done + STEP).min(captions.len());
        work.words += captions[work.done..end].iter().map(|it| it.text.split_whitespace().count()).sum::<usize>();
        work.done = end;

        let label = format!("{} words so far", work.words);
        let value = Some(end as f64 / captions.len() as f64);
        let looks = vec![Look::Beside(vec![Part::Progress(Progress { label, value })])];
        let card = Card { id: "words".to_owned(), title: "Counting words".to_owned(), looks };
        if let Err(refusal) = cards::show(&card) {
            log::write(&format!("The count wasn't shown: {refusal:?}"));
        }
    });
}
```

Call `small_steps::begin()` for each new video, and `small_steps::go_on()` on both `playing-changed` and `position-changed`. The counting continues while the video plays.

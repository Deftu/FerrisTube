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

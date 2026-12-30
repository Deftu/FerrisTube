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
        Ok(answer) if answer.status == 200 => show(answer.body.clone(), "The balloon"),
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

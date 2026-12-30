use exports::ferristube::extension::events::Guest;
use ferristube::extension::types::{Card, Event, Look, Part, Text, TextStyle};
use ferristube::extension::{cards, log, playing};

wit_bindgen::generate!({ path: "wit", world: "extension" });

struct MyExtension;

export!(MyExtension);

impl Guest for MyExtension {
    // Runs once, before anything else.
    fn start() {
        log::write("Hello from my extension");
    }

    // Runs for every event.
    fn handle(event: Event) {
        if let Event::PlayingChanged = event {
            draw();
        }
    }
}

fn draw() {
    let Some(now) = playing::now() else { return cards::hide("hello") };
    let text = format!("You're watching {}", now.video.title);
    let card = Card {
        id: "hello".to_owned(),
        title: "My extension".to_owned(),
        looks: vec![Look::Beside(vec![Part::Text(Text { text, style: TextStyle::Normal })])],
    };
    if let Err(refusal) = cards::show(&card) {
        log::write(&format!("The card wasn't shown: {refusal:?}"));
    }
}

//! The recipes of the documentation, in one extension that tries them all. Each has a file of its own.

mod last_words;
mod new_video;
mod notes;
mod picture;
mod random;
mod small_steps;
mod spot;

use exports::ferristube::extension::events::Guest;
use ferristube::extension::types::Event;

wit_bindgen::generate!({ path: "../template/wit", world: "extension" });

struct Recipes;

export!(Recipes);

impl Guest for Recipes {
    fn start() {
        last_words::remember_panics();
    }

    fn handle(event: Event) {
        match event {
            Event::PlayingChanged => {
                if new_video::is_new() {
                    notes::ask();
                    picture::ask();
                    small_steps::begin();
                }
                spot::place();
                small_steps::go_on();
            }
            Event::PositionChanged(_) => small_steps::go_on(),
            Event::Pressed(press) => random::press(&press.text),
            Event::Response(response) => {
                picture::receive(&response);
                notes::receive(response);
            }
            Event::SettingsChanged => notes::ask(),
        }
    }
}

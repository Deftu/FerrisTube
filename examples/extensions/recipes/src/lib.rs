//! The recipes of the documentation, in one extension that tries them all. Each has a file of its own.

mod corner;
mod last_words;
mod new_video;
mod notes;
mod picture;
mod random;
mod small_steps;
mod spot;

use exports::ferristube::extension::events::Guest;
use exports::ferristube::extension::picture_hooks::Guest as PictureGuest;
use ferristube::extension::picture::CutOut;
use ferristube::extension::types::Event;

wit_bindgen::generate!({ path: "../template/wit", world: "extension-with-picture" });

struct Recipes;

export!(Recipes);

impl Guest for Recipes {
    fn start() {
        last_words::remember_panics();
        corner::watch();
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

impl PictureGuest for Recipes {
    fn see(cut_out: CutOut, pixels: Vec<u8>) {
        corner::see(cut_out, &pixels);
    }
}

use gpui::{App, Bounds, Direction, Pixels};
use serde::{Deserialize, Serialize};

use crate::settings::Settings;

// Of the languages that YouTube has. "iw" is its code for Hebrew.
const RIGHT_TO_LEFT: [&str; 5] = ["ar", "fa", "he", "iw", "ur"];

// The side that the pages start on.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(from = "String", into = "String")]
pub enum PageDirection {
    // The one of YouTube's language.
    #[default]
    Automatic,
    LeftToRight,
    RightToLeft,
}

impl PageDirection {
    pub const ALL: [Self; 3] = [Self::Automatic, Self::LeftToRight, Self::RightToLeft];

    pub fn name(self) -> &'static str {
        match self {
            Self::Automatic => "Automatic",
            Self::LeftToRight => "Left to right",
            Self::RightToLeft => "Right to left",
        }
    }

    fn id(self) -> &'static str {
        match self {
            Self::Automatic => "automatic",
            Self::LeftToRight => "left-to-right",
            Self::RightToLeft => "right-to-left",
        }
    }

    // After anything that it depends on has changed.
    pub fn follow(cx: &mut App) {
        let settings = cx.global::<Settings>();
        let is_rtl = match settings.page_direction {
            Self::Automatic => {
                settings.language.as_deref().or(settings.found_language.as_deref()).is_some_and(is_right_to_left)
            }
            Self::LeftToRight => false,
            Self::RightToLeft => true,
        };
        cx.set_direction(if is_rtl { Direction::RightToLeft } else { Direction::LeftToRight });
    }
}

fn is_right_to_left(code: &str) -> bool {
    let language = code.split('-').next().unwrap_or_default();
    RIGHT_TO_LEFT.contains(&language)
}

// What an arrow key means in a line. `left` goes back in it, also where back is on the right.
pub fn arrow_key<'a>(key: &'a str, cx: &App) -> &'a str {
    match key {
        "left" if cx.direction().is_rtl() => "right",
        "right" if cx.direction().is_rtl() => "left",
        key => key,
    }
}

// The horizontal place that is `distance` away from where the lines in `bounds` end.
pub fn before_end(bounds: Bounds<Pixels>, distance: Pixels, cx: &App) -> Pixels {
    if cx.direction().is_rtl() { bounds.left() + distance } else { bounds.right() - distance }
}

impl From<String> for PageDirection {
    fn from(id: String) -> Self {
        Self::ALL.into_iter().find(|direction| direction.id() == id).unwrap_or_default()
    }
}

impl From<PageDirection> for String {
    fn from(direction: PageDirection) -> Self {
        direction.id().to_owned()
    }
}

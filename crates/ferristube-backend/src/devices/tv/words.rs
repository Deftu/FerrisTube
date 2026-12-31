use ferristube_cast::{MAX_LINKED, Problem};
use ferristube_innertube::Audience;
use gpui::SharedString;

use super::LeftOut;

const PRIVATE: &str = "Private videos can't go to a TV.";
const UNSURE: &str = "FerrisTube couldn't find out whether this video is private, so it stays here. Try again.";

// The question about the first unlisted video.
pub const UNLISTED_TITLE: &str = "Play it on the TV?";
pub const UNLISTED: &str = "This video is unlisted. Everyone in the room can see it on the TV.";
pub const PLAY_ON_TV: &str = "Play on TV";

// For a video that never goes to a TV.
pub fn refusal(audience: Audience) -> &'static str {
    if audience == Audience::Private { PRIVATE } else { UNSURE }
}

pub fn about_left_out(left_out: &LeftOut) -> Option<&'static str> {
    match (left_out.has_unlisted, left_out.has_others) {
        (false, false) => None,
        (false, true) => Some("Videos in your queue that may be private were left out."),
        (true, false) => Some("Unlisted videos in your queue were left out. Send one by itself to allow them."),
        (true, true) => Some(
            "Videos in your queue that aren't public were left out. Send an unlisted one by itself to allow those.",
        ),
    }
}

pub fn explain(problem: Problem, name: &str) -> SharedString {
    let text = match problem {
        Problem::Offline => "YouTube can't be reached. Check your connection and try again.".into(),
        Problem::WrongCode => "This code doesn't work. Check it, or get a new one on the TV.".into(),
        Problem::TvOff => format!("YouTube isn't open on {name}. Open it there and try again."),
        Problem::NotReached => format!("{name} doesn't answer. Try again."),
        Problem::NotOpened => format!("{name} didn't open YouTube. Open it there yourself and try again."),
        Problem::Refused => format!("YouTube didn't allow a connection to {name}."),
        Problem::Lost => format!("The connection to {name} was lost."),
        Problem::Closed => format!("YouTube was closed on {name}."),
        Problem::TooMany => format!("You have {MAX_LINKED} linked TVs already. Remove one first."),
    };
    text.into()
}

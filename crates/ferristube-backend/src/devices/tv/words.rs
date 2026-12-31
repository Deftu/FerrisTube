use ferristube_cast::{MAX_LINKED, Problem};
use ferristube_innertube::Audience;
use gpui::SharedString;

const NOT_PUBLIC: &str = "Only public videos can go to a TV. This one is private or unlisted.";
const UNSURE: &str = "FerrisTube couldn't find out whether this video is public, so it stays here. Try again.";

// For a video that not everyone can see.
pub fn refusal(audience: Audience) -> &'static str {
    if audience == Audience::Few { NOT_PUBLIC } else { UNSURE }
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

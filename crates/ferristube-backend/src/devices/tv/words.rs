use ferristube_cast::{MAX_LINKED, Problem};
use ferristube_innertube::Audience;
use ferristube_text::{Text, devices as texts};
use gpui::SharedString;

use super::LeftOut;

// The question about the first unlisted video.
pub const UNLISTED_TITLE: Text = texts::TV_UNLISTED_TITLE;
pub const UNLISTED: Text = texts::TV_UNLISTED;
pub const PLAY_ON_TV: Text = texts::TV_UNLISTED_BUTTON;

// For a video that never goes to a TV.
pub fn refusal(audience: Audience) -> &'static str {
    if audience == Audience::Private { texts::TV_PRIVATE.get() } else { texts::TV_UNSURE.get() }
}

pub fn about_left_out(left_out: &LeftOut) -> Option<&'static str> {
    let text = match (left_out.has_unlisted, left_out.has_others) {
        (false, false) => return None,
        (false, true) => texts::TV_LEFT_OUT_PRIVATE,
        (true, false) => texts::TV_LEFT_OUT_UNLISTED,
        (true, true) => texts::TV_LEFT_OUT_BOTH,
    };
    Some(text.get())
}

// Without a name for a TV that isn't linked yet.
pub fn explain(problem: Problem, name: Option<&str>) -> SharedString {
    let (named, unnamed): (fn(&str) -> String, Text) = match problem {
        Problem::Offline => return texts::TV_OFFLINE.get().into(),
        Problem::WrongCode => return texts::TV_WRONG_CODE.get().into(),
        Problem::TooMany => return texts::tv_too_many(MAX_LINKED).into(),
        Problem::TvOff => (texts::tv_off, texts::TV_OFF_UNNAMED),
        Problem::NotReached => (texts::tv_not_reached, texts::TV_NOT_REACHED_UNNAMED),
        Problem::NotOpened => (texts::tv_not_opened, texts::TV_NOT_OPENED_UNNAMED),
        Problem::Refused => (texts::tv_refused, texts::TV_REFUSED_UNNAMED),
        Problem::Lost => (texts::tv_lost, texts::TV_LOST_UNNAMED),
        Problem::Closed => (texts::tv_closed, texts::TV_CLOSED_UNNAMED),
    };
    name.map_or_else(|| unnamed.get().into(), |name| named(name).into())
}

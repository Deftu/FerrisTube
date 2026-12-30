use anyhow::Error;
use ferristube_innertube::Refused;
use gpui::SharedString;
use log::Level;

// What to say about a video that didn't load, and whether signing in helps.
pub fn explain(error: &Error, is_signed_in: bool) -> (SharedString, bool) {
    let refused = error.downcast_ref::<Refused>();
    // A premiere that hasn't started is no fault.
    let level = if refused.is_some_and(Refused::is_offline) { Level::Info } else { Level::Error };
    log::log!(level, "the video didn't load: {error:#}");
    let needs_sign_in = !is_signed_in && refused.is_some_and(Refused::needs_sign_in);
    let message = match refused {
        Some(_) if needs_sign_in => "YouTube wants you to sign in to watch this video.".into(),
        Some(refused) => refused.reason.clone().into(),
        None => "Something went wrong while loading the video. Check your connection and try again.".into(),
    };
    (message, needs_sign_in)
}

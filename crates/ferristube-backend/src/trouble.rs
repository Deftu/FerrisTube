use anyhow::Error;
use ferristube_innertube::Refused;
use gpui::SharedString;
use log::Level;
use reqwest::Error as RequestError;

// How loud the log is about something that failed. Without a connection, that's no fault.
pub fn unless_offline(error: &Error, usual: Level) -> Level {
    let is_offline = |cause: &RequestError| cause.is_connect() || cause.is_timeout();
    let is_offline = error.chain().filter_map(|cause| cause.downcast_ref::<RequestError>()).any(is_offline);
    if is_offline { Level::Info } else { usual }
}

// What to say about a video that didn't load, and whether signing in helps.
pub fn explain(error: &Error, is_signed_in: bool) -> (SharedString, bool) {
    let refused = error.downcast_ref::<Refused>();
    // A premiere that hasn't started is no fault.
    let is_early = refused.is_some_and(Refused::is_offline);
    let level = if is_early { Level::Info } else { unless_offline(error, Level::Error) };
    log::log!(level, "the video didn't load: {error:#}");
    let needs_sign_in = !is_signed_in && refused.is_some_and(Refused::needs_sign_in);
    let message = match refused {
        Some(_) if needs_sign_in => "YouTube wants you to sign in to watch this video.".into(),
        Some(refused) => refused.reason.clone().into(),
        None => "Something went wrong while loading the video. Check your connection and try again.".into(),
    };
    (message, needs_sign_in)
}

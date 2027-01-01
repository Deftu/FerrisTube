use jiff::Timestamp;

// Why the system says that the app ended the last time.
#[derive(Clone, Debug)]
pub struct LastEnd {
    pub at: Timestamp,
    pub is_crash: bool,
    // It hung, and the system or the person ended it. Counts as a crash too.
    pub is_freeze: bool,
    pub why: String,
}

// Blocks for a moment. Only Android keeps that, from version 11 on.
#[cfg(target_os = "android")]
pub fn last_end() -> Option<LastEnd> {
    use ferristube_android_sys::call_static_text;

    let text = call_static_text("Phone", "lastEnd", &[]).ok()??;
    let (first, why) = text.split_once('\n')?;
    let (at, kind) = first.split_once(' ')?;
    let at = Timestamp::from_millisecond(at.parse().ok()?).ok()?;
    Some(LastEnd { at, is_crash: kind != "usual", is_freeze: kind == "freeze", why: why.to_owned() })
}

#[cfg(not(target_os = "android"))]
pub fn last_end() -> Option<LastEnd> {
    None
}

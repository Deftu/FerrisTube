use gpui::{App, Global};

use crate::settings::Settings;

// While every video starts in theater mode: how this one is shown. It stays apart from the person's own
// setting, which counts again once that is switched off.
#[derive(Default)]
struct ThisVideo(Option<bool>);

impl Global for ThisVideo {}

pub fn is_theater(cx: &App) -> bool {
    let started = cx.try_global::<ThisVideo>().and_then(|video| video.0);
    started.filter(|_| starts_in_theater(cx)).unwrap_or_else(|| cx.global::<Settings>().theater)
}

fn starts_in_theater(cx: &App) -> bool {
    cx.global::<Settings>().playback.starts_in_theater
}

// Goes before every video that opens on its page.
pub fn start_video(cx: &mut App) {
    let started = starts_in_theater(cx).then_some(true);
    cx.default_global::<ThisVideo>().0 = started;
}

pub fn toggle_theater(cx: &mut App) {
    let is_wanted = !is_theater(cx);
    if starts_in_theater(cx) {
        cx.default_global::<ThisVideo>().0 = Some(is_wanted);
    } else {
        cx.global_mut::<Settings>().theater = is_wanted;
        cx.global::<Settings>().save(cx);
    }
}

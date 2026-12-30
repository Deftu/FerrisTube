use ferristube_gpui_sys::keep_on_top;
use gpui::{App, Global, Window};

use crate::settings::Settings;

// Until the app closes. The settings can say it for good.
#[derive(Default)]
struct ForNow(bool);

impl Global for ForNow {}

pub fn is_on_top(cx: &App) -> bool {
    cx.try_global::<ForNow>().is_some_and(|for_now| for_now.0) || cx.global::<Settings>().feel.stays_on_top
}

// Switching it off also counts for what the settings say.
pub fn set_on_top(is_on_top: bool, window: &Window, cx: &mut App) {
    cx.default_global::<ForNow>().0 = is_on_top;
    if !is_on_top && cx.global::<Settings>().feel.stays_on_top {
        cx.global_mut::<Settings>().feel.stays_on_top = false;
        cx.global::<Settings>().save(cx);
    }
    keep_on_top(window, is_on_top);
    cx.refresh_windows();
}

use std::mem::replace;
use std::time::Duration;

use ferristube_gpui_sys::{FloatingPlace, WindowPlace};
use gpui::{App, Context, Subscription, Task, Window};
use serde::{Deserialize, Serialize};

use crate::feel::place;
use crate::settings::Settings;

// After the last change of a window's place.
const SETTLE: Duration = Duration::from_millis(500);

// Where the small windows were. The main one's place belongs to `SavedFeel`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SavedWindows {
    pub pip: Option<[i32; 4]>,
    #[serde(with = "place")]
    pub chat: Option<WindowPlace>,
}

// Keeps the place of a small window while it's open.
pub struct PlaceKeeper {
    _bounds: Subscription,
}

impl PlaceKeeper {
    // `keep` writes the place and says whether it's a new one.
    pub fn start<T: 'static>(
        window: &mut Window,
        cx: &mut Context<T>,
        keep: fn(&Window, &mut SavedWindows) -> bool,
    ) -> Self {
        let mut settle: Option<Task<()>> = None;
        let bounds = cx.observe_window_bounds(window, move |_, window, cx| {
            // A new one ends the last.
            drop(settle.replace(cx.spawn_in(window, async move |_, cx| {
                cx.background_executor().timer(SETTLE).await;
                let _ = cx.update(|window, cx| Self::save(window, keep, cx));
            })));
        });
        Self { _bounds: bounds }
    }

    pub fn save(window: &Window, keep: fn(&Window, &mut SavedWindows) -> bool, cx: &mut App) {
        let mut windows = cx.global::<Settings>().windows.clone();
        if keep(window, &mut windows) {
            cx.global_mut::<Settings>().windows = windows;
            cx.global::<Settings>().save(cx);
        }
    }
}

pub fn keep_pip(window: &Window, windows: &mut SavedWindows) -> bool {
    let place = FloatingPlace::of(window).map(FloatingPlace::numbers);
    place.is_some() && replace(&mut windows.pip, place) != place
}

pub fn keep_chat(window: &Window, windows: &mut SavedWindows) -> bool {
    let place = WindowPlace::of(window).filter(|_| !window.is_fullscreen());
    place.is_some() && replace(&mut windows.chat, place) != place
}

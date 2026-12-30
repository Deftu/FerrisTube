use gpui::{App, Window};

use super::kept::Restored;
use crate::extensions::Extensions;
use crate::page_direction::PageDirection;
use crate::preferences::{Changed, Preferences};
use crate::settings::Settings;
use crate::user_extensions::UserExtensions;

pub fn apply(restored: Restored, window: &Window, cx: &mut App) {
    let new = restored.settings;
    let old = cx.global::<Settings>().clone();
    cx.global_mut::<Settings>().clone_from(&new);
    // A change of one reads all of them again.
    let first = cx.global::<Extensions>().infos().next();
    if let Some(info) = first {
        Extensions::change(info, |_| {}, cx);
    }
    cx.global::<Settings>().save(cx);
    PageDirection::follow(cx);
    UserExtensions::of(cx).update(cx, |extensions, cx| {
        for (id, is_on) in &restored.switched {
            extensions.turn(id, *is_on, cx);
        }
        cx.notify();
    });
    if new.appearance != old.appearance {
        Preferences::set_appearance(new.appearance, cx);
    }
    if new.app_icon != old.app_icon {
        new.app_icon.choose(window, cx);
    }
    let is_new_locale = (&new.language, &new.location) != (&old.language, &old.location);
    let change = if new.restricted_mode != old.restricted_mode {
        Some(Changed::Videos)
    } else {
        // Pages in the background remember how they show their list.
        (is_new_locale || new.subscriptions_as_list != old.subscriptions_as_list).then_some(Changed::Pages)
    };
    Preferences::of(cx).update(cx, |preferences, cx| {
        if let Some(change) = change {
            preferences.apply(change, cx);
        }
        if is_new_locale {
            preferences.forget(cx);
            preferences.load(cx);
        }
    });
    cx.refresh_windows();
}

use ferristube_gpui_sys::{SYSTEM, bring_to_front, close_window};
use ferristube_innertube::FeedKind;
use gpui::{AnyWindowHandle, App, Global, KeyBinding, Menu, MenuItem, OsAction, actions};

use crate::navigation::Place;
use crate::root::Root;
use crate::text_input::{Copy, Cut, Paste, SelectAll};

actions!(
    menu_bar,
    [Hide, HideOthers, ShowAll, Minimize, Zoom, CloseWindow, Quit, Home, Subscriptions, History, Downloads]
);

struct MainWindow(AnyWindowHandle);

impl Global for MainWindow {}

// The menus at the top of the screen, on a system that has them there.
pub fn start(window: AnyWindowHandle, cx: &mut App) {
    if !SYSTEM.has_menu_bar {
        return;
    }
    cx.set_global(MainWindow(window));
    cx.on_action(|_: &Hide, cx| cx.hide());
    cx.on_action(|_: &HideOthers, cx| cx.hide_other_apps());
    cx.on_action(|_: &ShowAll, cx| cx.unhide_other_apps());
    cx.on_action(|_: &Quit, cx| cx.quit());
    cx.on_action(move |_: &Minimize, cx| {
        cx.defer(move |cx| {
            let _ = window.update(cx, |_, window, _| window.minimize_window());
        });
    });
    cx.on_action(move |_: &Zoom, cx| {
        cx.defer(move |cx| {
            let _ = window.update(cx, |_, window, _| window.zoom_window());
        });
    });
    cx.on_action(move |_: &CloseWindow, cx| {
        cx.defer(move |cx| {
            let _ = window.update(cx, |_, window, cx| close_window(window, cx));
        });
    });
    cx.on_action(|_: &Home, cx| show(Place::HOME, cx));
    cx.on_action(|_: &Subscriptions, cx| show(Place::Feed(FeedKind::Subscriptions), cx));
    cx.on_action(|_: &History, cx| show(Place::Feed(FeedKind::History), cx));
    cx.on_action(|_: &Downloads, cx| show(Place::Downloads, cx));
    cx.bind_keys([
        KeyBinding::new("cmd-h", Hide, None),
        KeyBinding::new("alt-cmd-h", HideOthers, None),
        KeyBinding::new("cmd-m", Minimize, None),
        KeyBinding::new("cmd-w", CloseWindow, None),
        KeyBinding::new("cmd-q", Quit, None),
    ]);
    cx.set_menus([
        Menu::new("FerrisTube").items([
            MenuItem::action("Hide FerrisTube", Hide),
            MenuItem::action("Hide Others", HideOthers),
            MenuItem::action("Show All", ShowAll),
            MenuItem::separator(),
            MenuItem::action("Quit FerrisTube", Quit),
        ]),
        Menu::new("Edit").items([
            MenuItem::os_action("Cut", Cut, OsAction::Cut),
            MenuItem::os_action("Copy", Copy, OsAction::Copy),
            MenuItem::os_action("Paste", Paste, OsAction::Paste),
            MenuItem::os_action("Select All", SelectAll, OsAction::SelectAll),
        ]),
        Menu::new("Window").items([
            MenuItem::action("Minimize", Minimize),
            MenuItem::action("Zoom", Zoom),
            MenuItem::action("Close Window", CloseWindow),
        ]),
    ]);
    // For a right click on the app's icon in the Dock. The system adds its own entries below.
    cx.set_dock_menu(vec![
        MenuItem::action("Home", Home),
        MenuItem::action("Subscriptions", Subscriptions),
        MenuItem::action("History", History),
        MenuItem::action("Downloads", Downloads),
    ]);
}

fn show(place: Place, cx: &mut App) {
    let Some(&MainWindow(window)) = cx.try_global() else { return };
    cx.defer(move |cx| {
        let _ = window.update(cx, |root, window, cx| {
            bring_to_front(window, cx);
            if let Ok(root) = root.downcast::<Root>() {
                root.update(cx, |root, cx| root.go(place, cx));
            }
        });
    });
}

// For a click on the app's icon while it runs, also without a window that shows.
pub fn reopen(cx: &mut App) {
    if let Some(&MainWindow(window)) = cx.try_global() {
        let _ = window.update(cx, |_, window, cx| bring_to_front(window, cx));
    }
}

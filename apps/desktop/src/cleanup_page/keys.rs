use gpui::{App, KeyBinding, actions};

pub const PAGE: &str = "Cleanup";
pub const FILTER: &str = "CleanupFilter";
pub const LIST: &str = "CleanupList";
pub const MENU: &str = "CleanupMenu";

actions!(
    cleanup,
    [
        SelectAll,
        Dismiss,
        Remove,
        NextControl,
        PreviousControl,
        Up,
        Down,
        PageUp,
        PageDown,
        First,
        Last,
        ExtendUp,
        ExtendDown,
        ExtendPageUp,
        ExtendPageDown,
        ExtendToFirst,
        ExtendToLast,
        Toggle,
        Open,
        MenuUp,
        MenuDown,
        Choose,
        GoToList
    ]
);

pub fn bind(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("ctrl-a", SelectAll, Some(PAGE)),
        KeyBinding::new("cmd-a", SelectAll, Some(PAGE)),
        KeyBinding::new("escape", Dismiss, Some(PAGE)),
        KeyBinding::new("delete", Remove, Some(PAGE)),
        KeyBinding::new("tab", NextControl, Some(PAGE)),
        KeyBinding::new("shift-tab", PreviousControl, Some(PAGE)),
        KeyBinding::new("enter", GoToList, Some(FILTER)),
        KeyBinding::new("down", GoToList, Some(FILTER)),
        KeyBinding::new("up", Up, Some(LIST)),
        KeyBinding::new("down", Down, Some(LIST)),
        KeyBinding::new("pageup", PageUp, Some(LIST)),
        KeyBinding::new("pagedown", PageDown, Some(LIST)),
        KeyBinding::new("home", First, Some(LIST)),
        KeyBinding::new("end", Last, Some(LIST)),
        KeyBinding::new("shift-up", ExtendUp, Some(LIST)),
        KeyBinding::new("shift-down", ExtendDown, Some(LIST)),
        KeyBinding::new("shift-pageup", ExtendPageUp, Some(LIST)),
        KeyBinding::new("shift-pagedown", ExtendPageDown, Some(LIST)),
        KeyBinding::new("shift-home", ExtendToFirst, Some(LIST)),
        KeyBinding::new("shift-end", ExtendToLast, Some(LIST)),
        KeyBinding::new("space", Toggle, Some(LIST)),
        KeyBinding::new("enter", Open, Some(LIST)),
        KeyBinding::new("up", MenuUp, Some(MENU)),
        KeyBinding::new("down", MenuDown, Some(MENU)),
        KeyBinding::new("enter", Choose, Some(MENU)),
        KeyBinding::new("space", Choose, Some(MENU)),
    ]);
}

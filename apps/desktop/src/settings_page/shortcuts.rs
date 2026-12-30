use gpui::prelude::*;
use gpui::{Context, Div, div};

use super::SettingsPage;
use crate::theme::Theme;

pub const SHORTCUTS: (&str, &str, &str) =
    ("shortcuts", "Keyboard shortcuts", "keys hotkeys keybinds bindings change player play pause shorts");

impl SettingsPage {
    pub(super) fn render_shortcuts(&self, theme: &Theme, cx: &Context<Self>) -> Div {
        self.marked(div().relative().child(self.shortcuts.clone()), SHORTCUTS.0, theme, cx)
    }
}

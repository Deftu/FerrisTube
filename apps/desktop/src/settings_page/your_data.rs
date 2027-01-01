use gpui::prelude::*;
use gpui::{Context, Div, div};

use super::SettingsPage;
use super::buttons::button;
use super::rows::{card, heading, row};
use crate::theme::Theme;
use crate::your_data::YourData;

// The id, the name, and other words to find it with.
pub const DELETE_DATA: (&str, &str, &str) = (
    "delete-data",
    "Delete all my data",
    "erase remove wipe reset clear everything cache history downloads sign out uninstall privacy",
);
const ABOUT: &str =
    "Everything FerrisTube has saved on this computer. You'll see what goes before anything is deleted.";

impl SettingsPage {
    pub(super) fn render_your_data(&self, theme: &Theme, cx: &Context<Self>) -> Div {
        let (id, name, _) = DELETE_DATA;
        let delete = self
            .reachable(button(id, "Delete", theme), id, true)
            .on_click(cx.listener(|_, _, window, cx| YourData::of(cx).update(cx, |data, cx| data.ask(window, cx))));
        let delete = row("delete-data-row", name, Some(ABOUT), theme).child(delete);
        div().child(heading("Your data", None, theme)).child(card(theme).child(self.marked(delete, id, theme, cx)))
    }
}

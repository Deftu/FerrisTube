use ferristube_backend::{Word, word};
use gpui::prelude::*;
use gpui::{Context, Div, div, relative};

use super::SettingsPage;
use super::buttons::button;
use super::rows::{card, heading, row};
use crate::backup::Backups;
use crate::theme::Theme;

const SAVE: &str = "save-backup";
const RESTORE: &str = "restore-backup";
const SAVE_TEXT: &str = "Your settings, the list of your extensions and your subscriptions, as a file.";
const RESTORE_TEXT: &str =
    "From a FerrisTube backup. Subscriptions also from Google Takeout (subscriptions.csv) or NewPipe (.json).";

// The id, the name, and other words to find it with.
pub const BACKUP: &[(&str, &str, &str)] = &[
    (SAVE, "Save a backup", "export settings extensions subscriptions channels file copy"),
    (
        RESTORE,
        "Restore a backup",
        "import settings extensions subscriptions channels file google takeout newpipe csv json",
    ),
];

impl SettingsPage {
    pub(super) fn render_backup(&self, theme: &Theme, cx: &Context<Self>) -> Div {
        let backups = Backups::of(cx);
        let save = self
            .reachable(button(SAVE, "Save", theme), SAVE, true)
            .on_click(cx.listener(|_, _, _, cx| Backups::of(cx).update(cx, Backups::ask_to_save)));
        let restore = self
            .reachable(button(RESTORE, "Choose file", theme), RESTORE, true)
            .on_click(cx.listener(|_, _, _, cx| Backups::of(cx).update(cx, |backups, cx| backups.choose_file(cx))));
        let save = row(("backup-row", 0_usize), "Save a backup", Some(SAVE_TEXT), theme).child(save);
        let restore = row(("backup-row", 1_usize), "Restore a backup", Some(RESTORE_TEXT), theme).child(restore);
        let channels = backups.read(cx).state().map(|state| {
            let is_busy = backups.read(cx).is_subscribing();
            let label = if is_busy { word(Word::Cancel, cx) } else { "Remove".into() };
            let stop = button("backup-stop", label, theme).on_click(cx.listener(move |_, _, _, cx| {
                Backups::of(cx).update(cx, if is_busy { Backups::cancel } else { Backups::drop_channels });
            }));
            let show = button("backup-show", "Show", theme)
                .on_click(cx.listener(|_, _, _, cx| Backups::of(cx).update(cx, Backups::show_channels)));
            let text = div().max_w(relative(0.5)).text_color(theme.text_secondary).child(state);
            row(("backup-row", 2_usize), "Channels to subscribe to", None, theme)
                .child(text)
                .child(div().flex().flex_none().gap_2().child(stop).child(show))
        });
        let rows = card(theme)
            .child(self.marked(save, SAVE, theme, cx))
            .child(self.marked(restore, RESTORE, theme, cx))
            .children(channels);
        div().child(heading("Backup", None, theme)).child(rows)
    }
}

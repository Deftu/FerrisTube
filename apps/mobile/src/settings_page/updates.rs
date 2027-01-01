use ferristube_ui::theme::Theme;
use gpui::prelude::*;
use gpui::{App, Div, Role, div, px};

use super::SettingsPage;
use super::rows::{OFF, SIDE, switch_row};
use crate::readers::said;
use crate::settings::Settings;
use crate::trailer::MainPlayer;
use crate::updates::{RowWords, Updates, button, row_words};

const LOOKS: (&str, &str) = (
    "Look for new versions",
    "FerrisTube asks GitHub and ferristube.deftu.dev when it starts, and every 6 hours while it's open.",
);

impl SettingsPage {
    // Below the version. Nothing in a copy that never looks for updates.
    pub(super) fn render_updates(theme: &Theme, cx: &App) -> Option<Div> {
        let updates = Updates::of(cx).read(cx);
        if !updates.is_offered() {
            return None;
        }
        let player = cx.try_global::<MainPlayer>().and_then(|player| player.0.upgrade());
        let is_watching = player.is_some_and(|player| player.read(cx).is_there() && !player.read(cx).is_over());
        let RowWords { text, button: deed, is_checking } = row_words(updates, is_watching, cx);
        let deed = deed.map(|(deed, label)| {
            let button = button("version-button", label, theme).flex_none().bg(theme.chip);
            if is_checking {
                return button.opacity(OFF);
            }
            button.on_click(move |_, _, cx| Updates::of(cx).update(cx, |updates, cx| updates.act(deed, cx)))
        });
        let text = said(Role::Paragraph, text).flex_1().min_w(px(160.0)).text_color(theme.text_secondary);
        let state = div()
            .id("version-state")
            .px(px(SIDE))
            .pb_2()
            .flex()
            .flex_wrap()
            .items_center()
            .gap_x_4()
            .gap_y_2()
            .text_size(px(14.0))
            .line_height(px(20.0))
            .child(text)
            .children(deed);
        let is_on = cx.global::<Settings>().looks_for_updates;
        let (name, note) = LOOKS;
        let looks = switch_row("looks-for-updates", name.into(), Some(note), is_on, theme).on_click(move |_, _, cx| {
            Settings::change(|settings| settings.looks_for_updates = !is_on, cx);
            cx.refresh_windows();
        });
        Some(div().child(state).child(looks))
    }
}

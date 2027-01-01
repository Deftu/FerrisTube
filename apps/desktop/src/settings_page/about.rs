use gpui::prelude::*;
use gpui::{Context, Div, Role, div, px, rgb};

use super::SettingsPage;
use super::buttons::button;
use super::rows::{card, row, told_row};
use crate::app_icon::AppIcon;
use crate::browser::open_in_browser;
use crate::buttons::idle_pill;
use crate::fonts::Headline;
use crate::form::{focusable, link};
use crate::icons::Icon;
use crate::settings::Settings;
use crate::theme::{BRAND, Theme};
use crate::tooltip::tooltip;
use crate::updates::{RowWords, Updates, row_words};

pub const VERSION: &str = "version";
pub const LICENSE: &str = "license";
pub const SOURCE: &str = "source";
pub const SUPPORT: &str = "support";
pub const MUSIC: &str = "music";
pub const LOOKS: (&str, &str, &str) = (
    "looks-for-updates",
    "Look for new versions",
    "FerrisTube asks GitHub and ferristube.deftu.dev when it starts, and every 6 hours after that.",
);

const SOURCE_URL: &str = "https://github.com/Deftu/FerrisTube";
const SUPPORT_URL: &str = "https://ko-fi.com/deftu";
const MUSIC_URL: &str = "https://github.com/grapedjuice/aeri";
const LICENSE_URL: &str = "https://www.gnu.org/licenses/gpl-3.0.html";

const DEED: &str = "version-button";

const MUSIC_NOTE: &str = "We recommend Aeri, a desktop app made for it.";

impl SettingsPage {
    pub(super) fn render_about(&self, theme: &Theme, cx: &Context<Self>) -> Div {
        let link_row = |id: &'static str, name, note, text: &'static str, url| {
            let link = self.reachable(link((id, 1_usize), text, url, theme), id, true);
            self.marked(row(id, name, note, theme).child(link), id, theme, cx)
        };
        let chip = theme.chip;
        let heart = focusable("heart", theme)
            .role(Role::Link)
            .aria_label("Support FerrisTube on Ko-fi")
            .size(px(32.0))
            .flex()
            .items_center()
            .justify_center()
            .rounded_full()
            .hover(move |style| style.bg(chip))
            .tooltip(tooltip("Support FerrisTube"))
            .child(Icon::Heart.view(18.0, rgb(BRAND)))
            .on_click(|_, _, cx| open_in_browser(SUPPORT_URL, cx));
        let version = div().flex().items_center().gap_2().child(heart).child(env!("CARGO_PKG_VERSION"));
        let updates = Updates::of(cx).read(cx);
        let has_updates = updates.is_offered();
        let words = has_updates.then(|| row_words(updates));
        let (status, deed, is_checking) = match words {
            Some(RowWords { text, button, is_checking }) => (Some(text), button, is_checking),
            None => (None, None, false),
        };
        let deed = deed.map(|(deed, label)| {
            let base = if is_checking {
                idle_pill(DEED, theme).child(label.clone())
            } else {
                button(DEED, label.clone(), theme)
            };
            self.reachable(base, VERSION, true).role(Role::Button).aria_label(label).on_click(
                cx.listener(move |_, _, _, cx| Updates::of(cx).update(cx, |updates, cx| updates.act(deed, cx))),
            )
        });
        let version = told_row(VERSION, "Version", status, theme).child(version).children(deed);
        let looks = has_updates.then(|| {
            let is_on = cx.global::<Settings>().looks_for_updates;
            let (id, name, description) = LOOKS;
            self.switch_row(id, name, Some(description), is_on, true, theme, cx).on_click(cx.listener(
                move |_, _, _, cx| {
                    cx.global_mut::<Settings>().looks_for_updates = !is_on;
                    cx.global::<Settings>().save(cx);
                    cx.notify();
                },
            ))
        });
        div()
            .child(
                div().flex().items_center().gap_4().py_5().child(AppIcon::default().view(48.0)).child(
                    div()
                        .child(div().text_size(px(20.0)).line_height(px(28.0)).headline().child("FerrisTube"))
                        .child(div().text_color(theme.text_secondary).child("YouTube as a desktop app.")),
                ),
            )
            .child(
                card(theme)
                    .child(self.marked(version, VERSION, theme, cx))
                    .children(looks)
                    .child(link_row(LICENSE, "License", None, "GPL-3.0", LICENSE_URL))
                    .child(link_row(SOURCE, "Source code", None, "GitHub", SOURCE_URL))
                    .child(link_row(SUPPORT, "Support FerrisTube", None, "Ko-fi", SUPPORT_URL))
                    .child(link_row(MUSIC, "YouTube Music", Some(MUSIC_NOTE), "Aeri", MUSIC_URL)),
            )
            .child(self.render_faults(theme, cx))
            .child(
                div()
                    .pt_4()
                    .text_color(theme.text_secondary)
                    .child("FerrisTube is an independent project. YouTube and Google have no part in it."),
            )
    }
}

use gpui::prelude::*;
use gpui::{Context, Div, Role, div, px, rgb};

use super::SettingsPage;
use super::rows::{card, row};
use crate::app_icon::AppIcon;
use crate::browser::open_in_browser;
use crate::fonts::Headline;
use crate::form::{focusable, link};
use crate::icons::Icon;
use crate::theme::{BRAND, Theme};
use crate::tooltip::tooltip;

pub const VERSION: &str = "version";
pub const LICENSE: &str = "license";
pub const SOURCE: &str = "source";
pub const SUPPORT: &str = "support";
pub const MUSIC: &str = "music";

const SOURCE_URL: &str = "https://github.com/Deftu/FerrisTube";
const SUPPORT_URL: &str = "https://ko-fi.com/deftu";
const MUSIC_URL: &str = "https://github.com/grapedjuice/aeri";
const LICENSE_URL: &str = "https://www.gnu.org/licenses/gpl-3.0.html";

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
        let version = row(VERSION, "Version", None, theme)
            .child(div().flex().items_center().gap_2().child(heart).child(env!("CARGO_PKG_VERSION")));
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
                    .child(link_row(LICENSE, "License", None, "GPL-3.0", LICENSE_URL))
                    .child(link_row(SOURCE, "Source code", None, "GitHub", SOURCE_URL))
                    .child(link_row(SUPPORT, "Support FerrisTube", None, "Ko-fi", SUPPORT_URL))
                    .child(link_row(MUSIC, "YouTube Music", Some(MUSIC_NOTE), "Aeri", MUSIC_URL)),
            )
            .child(
                div()
                    .pt_4()
                    .text_color(theme.text_secondary)
                    .child("FerrisTube is an independent project. YouTube and Google have no part in it."),
            )
    }
}

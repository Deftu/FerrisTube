use gpui::prelude::*;
use gpui::{Context, Div, div, px};

use super::SettingsPage;
use super::rows::{card, row};
use crate::app_icon::AppIcon;
use crate::fonts::Headline;
use crate::form::link;
use crate::theme::Theme;

pub const VERSION: &str = "version";
pub const LICENSE: &str = "license";
pub const SOURCE: &str = "source";

const SOURCE_URL: &str = "https://github.com/Deftu/FerrisTube";
const LICENSE_URL: &str = "https://www.gnu.org/licenses/gpl-3.0.html";

impl SettingsPage {
    pub(super) fn render_about(&self, theme: &Theme, cx: &Context<Self>) -> Div {
        let link_row = |id: &'static str, name, text: &'static str, url| {
            let link = self.reachable(link((id, 1_usize), text, url, theme), id, true);
            self.marked(row(id, name, None, theme).child(link), id, theme, cx)
        };
        let version = row(VERSION, "Version", None, theme).child(env!("CARGO_PKG_VERSION"));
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
                    .child(link_row(LICENSE, "License", "GPL-3.0", LICENSE_URL))
                    .child(link_row(SOURCE, "Source code", "GitHub", SOURCE_URL)),
            )
            .child(
                div()
                    .pt_4()
                    .text_color(theme.text_secondary)
                    .child("FerrisTube is an independent project. YouTube and Google have no part in it."),
            )
    }
}

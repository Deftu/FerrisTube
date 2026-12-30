use std::path::PathBuf;

use gpui::prelude::*;
use gpui::{Context, Div, PathPromptOptions, div, px};

use super::SettingsPage;
use super::buttons::button;
use super::rows::{card, folder_label, heading, row};
use crate::navigation::PageEvent;
use crate::player::screenshots;
use crate::settings::Settings;
use crate::theme::Theme;

pub const SCREENSHOT_FOLDER: &str = "screenshot-folder";

impl SettingsPage {
    pub(super) fn render_screenshot_folder(&self, theme: &Theme, cx: &Context<Self>) -> Div {
        let folder = screenshots(cx);
        let is_chosen = cx.global::<Settings>().playback.screenshots.folder.is_some();
        let usual = is_chosen.then(|| {
            button("usual-screenshot-folder", "Use the default folder", theme)
                .on_click(cx.listener(|_, _, _, cx| Self::change_screenshot_folder(None, cx)))
        });
        let shown = folder.clone();
        let show = button("show-screenshots", "Show", theme).on_click(cx.listener(move |_, _, _, cx| {
            match shown.as_ref().filter(|folder| folder.is_dir()) {
                Some(folder) => cx.open_with_system(folder),
                None => {
                    let text = "This folder is made when you save your first screenshot.";
                    cx.emit(PageEvent::Notice(text.into()));
                }
            }
        }));
        let choose = self
            .reachable(button(SCREENSHOT_FOLDER, "Change", theme), SCREENSHOT_FOLDER, true)
            .on_click(cx.listener(|_, _, _, cx| Self::choose_screenshot_folder(cx)));
        let place = row("screenshot-folder-row", "Folder", None, theme)
            .flex_wrap()
            .child(div().flex().flex_none().gap_2().children(usual).child(show).child(choose));
        let path = folder.map(|folder| {
            div()
                .px(px(16.0))
                .pb_3()
                .text_size(px(12.0))
                .line_height(px(18.0))
                .text_color(theme.text_secondary)
                .child(folder_label(&folder, cx))
        });
        let place = self.marked(place, SCREENSHOT_FOLDER, theme, cx);
        div().child(heading("Screenshots", None, theme)).child(card(theme).child(place).children(path))
    }

    fn change_screenshot_folder(folder: Option<PathBuf>, cx: &mut Context<Self>) {
        Self::change_playback(|playback| playback.screenshots.folder = folder, cx);
    }

    fn choose_screenshot_folder(cx: &Context<Self>) {
        let options = PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some("Choose a folder for screenshots".into()),
        };
        cx.spawn(async move |this, cx| {
            let Ok(asked) = this.update(cx, |_, cx| cx.prompt_for_paths(options)) else { return };
            match asked.await {
                Ok(Ok(Some(folders))) => {
                    let _ = this.update(cx, |_, cx| Self::change_screenshot_folder(folders.into_iter().next(), cx));
                }
                Ok(Err(error)) => log::error!("asking for a folder: {error:#}"),
                _ => {}
            }
        })
        .detach();
    }
}

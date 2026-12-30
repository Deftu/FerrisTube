use std::path::PathBuf;

use ferristube_backend::downloads::{NOTICE, qualities, quality_name};
use ferristube_ui::downloads::megabytes;
use gpui::prelude::*;
use gpui::{Context, Div, KeyDownEvent, PathPromptOptions, Window, div, px};

use super::buttons::button;
use super::rows::{card, folder_label, heading, row};
use super::{OptionId, SettingsPage};
use crate::downloads::DownloadList;
use crate::form::{dropdown, menu, menu_entry};
use crate::navigation::PageEvent;
use crate::page_direction::arrow_key;
use crate::settings::Settings;
use crate::theme::Theme;

const FOLDER: &str = "downloads-folder";
const QUALITY: &str = "downloads-quality";
const CAPTIONS: &str = "downloads-captions";
const COMMENTS: &str = "downloads-comments";
const DETAILS: &str = "downloads-details";
const ASK: &str = "Ask every time";
const QUALITY_MENU: OptionId = ("downloads", QUALITY);

// The id, the name, and other words to find it with.
pub const DOWNLOADS: &[(&str, &str, &str)] = &[
    (FOLDER, "Folder", "where location space used disk"),
    (QUALITY, "Quality", "resolution audio only ask"),
    (CAPTIONS, "Download captions", "subtitles"),
    (COMMENTS, "Save the top comments", "replies"),
    (DETAILS, "Also save the details as a file", "export metadata json description tags"),
];

impl SettingsPage {
    pub(super) fn render_downloads(&self, theme: &Theme, window: &Window, cx: &Context<Self>) -> Div {
        let list = DownloadList::of(cx).read(cx);
        let saved = &cx.global::<Settings>().downloads;
        let folder = list.folder().clone();
        let shown = folder.clone();
        let used: u64 = list.snapshot().items.iter().map(|item| item.saved).sum();
        let choose = self
            .reachable(button(FOLDER, "Change", theme), FOLDER, true)
            .on_click(cx.listener(|this, _, _, cx| this.choose_folder(cx)));
        let show = button("show-downloads", "Show", theme).on_click(cx.listener(move |_, _, _, cx| {
            if shown.is_dir() {
                cx.open_with_system(&shown);
            } else {
                cx.emit(PageEvent::Notice("This folder is made when you download your first video.".into()));
            }
        }));
        let usual = saved.folder.is_some().then(|| {
            button("usual-folder", "Use the default folder", theme)
                .on_click(cx.listener(|_, _, _, cx| Self::change_folder(None, cx)))
        });
        let place = row("downloads-folder-row", "Folder", None, theme)
            .flex_wrap()
            .child(div().flex().flex_none().gap_2().children(usual).child(show).child(choose));
        let place = self.marked(place, FOLDER, theme, cx);
        let lines = [folder_label(&folder, cx), format!("{} used", megabytes(used)).into()];
        let place = card(theme).child(place).child(
            div()
                .px(px(16.0))
                .pb_3()
                .text_size(px(12.0))
                .line_height(px(18.0))
                .text_color(theme.text_secondary)
                .children(lines.map(|line| div().child(line)))
                .child("If you change the folder, videos you already downloaded stay in the old one."),
        );
        let quality =
            row("downloads-quality-row", "Quality", None, theme).child(self.render_quality_menu(theme, window, cx));
        let has_captions = saved.has_captions;
        let captions = self.switch_row(CAPTIONS, "Download captions", None, has_captions, true, theme, cx).on_click(
            cx.listener(move |_, _, _, cx| {
                cx.global_mut::<Settings>().downloads.has_captions = !has_captions;
                cx.global::<Settings>().save(cx);
                cx.notify();
            }),
        );
        let has_comments = saved.has_comments;
        let about_comments = Some("Up to 100, with names and text. They can take a while.");
        let comments = self
            .switch_row(COMMENTS, "Save the top comments", about_comments, has_comments, true, theme, cx)
            .on_click(cx.listener(move |_, _, _, cx| {
                cx.global_mut::<Settings>().downloads.has_comments = !has_comments;
                cx.global::<Settings>().save(cx);
                cx.notify();
            }));
        let exports_details = saved.exports_details;
        let about_details = Some("Title, description, chapters and more, in an .info.json file beside the video.");
        let details = self
            .switch_row(DETAILS, "Also save the details as a file", about_details, exports_details, true, theme, cx)
            .on_click(cx.listener(move |_, _, _, cx| {
                cx.global_mut::<Settings>().downloads.exports_details = !exports_details;
                cx.global::<Settings>().save(cx);
                cx.notify();
            }));
        div()
            .child(heading("Storage", None, theme))
            .child(place)
            .child(heading("New downloads", None, theme))
            .child(card(theme).child(self.marked(quality, QUALITY, theme, cx)).child(captions).child(comments))
            .child(heading("Saving as a video or audio file", None, theme))
            .child(card(theme).child(details))
            .child(div().pt_6().text_color(theme.text_secondary).child(NOTICE))
    }

    fn choose_folder(&self, cx: &Context<Self>) {
        let options = PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some("Choose a folder for downloads".into()),
        };
        cx.spawn(async move |this, cx| {
            let Ok(asked) = this.update(cx, |_, cx| cx.prompt_for_paths(options)) else { return };
            match asked.await {
                Ok(Ok(Some(folders))) => {
                    let _ = this.update(cx, |_, cx| Self::change_folder(folders.into_iter().next(), cx));
                }
                Ok(Err(error)) => log::error!("asking for a folder: {error:#}"),
                _ => {}
            }
        })
        .detach();
    }

    fn change_folder(folder: Option<PathBuf>, cx: &mut Context<Self>) {
        DownloadList::of(cx).update(cx, |list, cx| list.change_folder(folder, cx));
        cx.notify();
    }

    fn set_quality(index: usize, cx: &mut Context<Self>) {
        cx.global_mut::<Settings>().downloads.quality = index.checked_sub(1).and_then(|index| qualities().nth(index));
        cx.global::<Settings>().save(cx);
        cx.notify();
    }

    // The first entry asks every time.
    fn render_quality_menu(&self, theme: &Theme, window: &Window, cx: &Context<Self>) -> Div {
        let chosen = cx.global::<Settings>().downloads.quality.as_ref();
        let name = chosen.map_or(ASK.into(), quality_name);
        let index = chosen.and_then(|chosen| qualities().position(|quality| quality == *chosen));
        let index = index.map_or(0, |index| index + 1);
        let button = self
            .reachable(dropdown(QUALITY, name, theme), QUALITY, true)
            .on_click(cx.listener(|this, _, _, cx| {
                this.open_menu = (this.open_menu != Some(QUALITY_MENU)).then_some(QUALITY_MENU);
                cx.notify();
            }))
            .on_key_down(cx.listener(move |_, event: &KeyDownEvent, _, cx| {
                let next = match arrow_key(&event.keystroke.key, cx) {
                    _ if event.keystroke.modifiers.modified() => return,
                    "up" | "left" => index.saturating_sub(1),
                    "down" | "right" => (index + 1).min(qualities().count()),
                    _ => return,
                };
                cx.stop_propagation();
                Self::set_quality(next, cx);
            }));
        let menu = (self.open_menu == Some(QUALITY_MENU)).then(|| {
            let names = [ASK.into()].into_iter().chain(qualities().map(|quality| quality_name(&quality)));
            let entries = names.enumerate().map(|(entry, name)| {
                menu_entry(entry, name, entry == index, theme).on_click(cx.listener(move |this, _, _, cx| {
                    Self::set_quality(entry, cx);
                    this.close_menu(cx);
                }))
            });
            let this = cx.weak_entity();
            menu(entries.collect(), theme, window, move |_, cx| {
                let _ = this.update(cx, |this, cx| this.close_menu(cx));
            })
        });
        div().relative().flex_none().child(button).children(menu)
    }
}

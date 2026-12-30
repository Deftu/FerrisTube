use std::rc::Rc;

use ferristube_innertube::LikeStatus;
use ferristube_links_sys::{CAN_SHARE, share};
use ferristube_tidy::Part;
use ferristube_ui::icons::Icon;
use ferristube_ui::theme::Theme;
use gpui::prelude::*;
use gpui::{App, ClickEvent, ClipboardItem, Context, Div, FontWeight, Role, SharedString, Stateful, Window, div, px};

use super::details::Details;
use super::{Watch, WatchEvent};
use crate::downloads::{DownloadList, can_download, download_entry};
use crate::sheet::{Entry, Menu};
use crate::tools::hides;
use crate::video::Video;

const SIDE: f32 = 12.0;
const BUTTON: f32 = 36.0;

impl Watch {
    pub(super) fn render_actions(
        &self,
        details: &Details,
        theme: &Theme,
        cx: &Context<Self>,
    ) -> impl IntoElement + use<> {
        let (is_liked, is_disliked) =
            (details.like_status == LikeStatus::Liked, details.like_status == LikeStatus::Disliked);
        let rate = |wanted| cx.listener(move |this, _: &ClickEvent, _, cx| this.rate(wanted, cx));
        let like = part("like", if is_liked { Icon::Liked } else { Icon::Like }, "Like", details.likes(), theme)
            .aria_selected(is_liked)
            .rounded_l(px(BUTTON / 2.0))
            .on_click(rate(LikeStatus::Liked));
        let count = self.dislikes.as_ref();
        let dislike_icon = if is_disliked { Icon::Disliked } else { Icon::Dislike };
        let dislike = part("dislike", dislike_icon, "Dislike", count.map(|count| count.short.clone()), theme)
            .aria_label(count.map_or("Dislike".into(), |count| count.exact.clone()))
            .aria_selected(is_disliked)
            .rounded_r(px(BUTTON / 2.0))
            .on_click(rate(LikeStatus::Disliked));
        let rating = div()
            .flex_none()
            .flex()
            .items_center()
            .rounded_full()
            .bg(theme.chip)
            .child(like)
            .child(div().w(px(1.0)).h(px(20.0)).bg(theme.outline))
            .child(dislike);
        let share = part("share", Icon::Share, "Share", Some("Share".into()), theme)
            .rounded_full()
            .bg(theme.chip)
            .on_click(cx.listener(|this, _, _, cx| this.share_this(cx)));
        let save = part("save", Icon::Save, "Save", Some("Save".into()), theme).rounded_full().bg(theme.chip).on_click(
            cx.listener(|this, _, _, cx| {
                if let Some(video) = &this.video {
                    this.save(video.id.clone(), cx);
                }
            }),
        );
        div()
            .id("actions")
            .w_full()
            .px(px(SIDE))
            .pt_1()
            .pb_4()
            .flex()
            .gap_2()
            .overflow_x_scroll()
            .restrict_scroll_to_axis()
            .when(!hides(Part::LikeButtons, cx), |row| row.child(rating))
            .when(!hides(Part::ShareButton, cx), |row| row.child(share))
            .when(!hides(Part::SaveButton, cx), |row| row.child(save))
            .children(self.render_download(theme, cx))
    }

    // The same words as in `DownloadList::label`, which it's compared to.
    pub(super) fn render_download(&self, theme: &Theme, cx: &Context<Self>) -> Option<Stateful<Div>> {
        let video = self.video.as_ref()?;
        let (icon, label) = self
            .download
            .clone()
            .filter(|_| video.is_download || (can_download(video) && !hides(Part::DownloadButton, cx)))?;
        let button = part("download", icon, "Download", Some(label), theme).rounded_full().bg(theme.chip);
        Some(button.on_click(cx.listener(|this, _, _, cx| {
            if let Some(video) = this.video.clone() {
                let title = this.title().unwrap_or_else(|| video.title.clone());
                let video = Rc::new(Video { title, ..video.as_ref().clone() });
                DownloadList::of(cx).update(cx, |list, cx| list.ask(&video, cx));
            }
        })))
    }

    fn share_this(&mut self, cx: &mut Context<Self>) {
        if let Some(video) = &self.video {
            let (title, address) = (self.title().unwrap_or_else(|| video.title.clone()), short_address(video));
            if CAN_SHARE {
                if let Err(error) = share(Some(&title), &address) {
                    log::warn!("sharing: {error:#}");
                    cx.emit(WatchEvent::Say("The video couldn't be shared.".into()));
                }
            } else {
                cx.write_to_clipboard(ClipboardItem::new_string(address));
                cx.emit(WatchEvent::Say("Link copied".into()));
            }
        }
    }

    // For a related video.
    pub(super) fn offer(&mut self, video: &Rc<Video>, cx: &mut Context<Self>) {
        let this = cx.weak_entity();
        let copied = video.clone();
        let copy = Rc::new(move |_: &mut Window, cx: &mut App| {
            cx.write_to_clipboard(ClipboardItem::new_string(short_address(&copied)));
            let _ = this.update(cx, |_, cx| cx.emit(WatchEvent::Say("Link copied".into())));
        });
        let mut entries = Vec::with_capacity(4);
        if CAN_SHARE {
            let (this, shared) = (cx.weak_entity(), video.clone());
            entries.push(Entry::new(
                Icon::Share,
                "Share",
                Rc::new(move |_, cx| {
                    if let Err(error) = share(Some(&shared.title), &short_address(&shared)) {
                        log::warn!("sharing: {error:#}");
                        let trouble = WatchEvent::Say("The video couldn't be shared.".into());
                        let _ = this.update(cx, |_, cx| cx.emit(trouble));
                    }
                }),
            ));
        }
        let (this, id) = (cx.weak_entity(), video.id.clone());
        let save = move |_: &mut Window, cx: &mut App| {
            let _ = this.update(cx, |this, cx| this.save(id.clone(), cx));
        };
        entries.push(Entry::new(Icon::Save, "Save to playlist", Rc::new(save)));
        entries.extend(download_entry(video, cx));
        entries.push(Entry::new(Icon::Copy, "Copy link", copy));
        cx.emit(WatchEvent::Menu(Menu { entries, ..Menu::default() }));
    }
}

fn short_address(video: &Video) -> String {
    format!("https://youtu.be/{}", video.id)
}

pub fn pill(id: &'static str, label: &'static str, theme: &Theme) -> Stateful<Div> {
    let pressed = theme.chip_hover;
    div()
        .id(id)
        .role(Role::Button)
        .aria_label(label)
        .flex_none()
        .h(px(BUTTON))
        .px(px(12.0))
        .flex()
        .items_center()
        .rounded_full()
        .bg(theme.chip)
        .text_size(px(13.0))
        .font_weight(FontWeight::MEDIUM)
        .active(move |pill| pill.bg(pressed))
        .child(label)
}

fn part(id: &'static str, icon: Icon, label: &'static str, text: Option<SharedString>, theme: &Theme) -> Stateful<Div> {
    let pressed = theme.chip_hover;
    div()
        .id(id)
        .role(Role::Button)
        .aria_label(label)
        .flex_none()
        .h(px(BUTTON))
        .px(px(12.0))
        .flex()
        .items_center()
        .gap(px(6.0))
        .text_size(px(13.0))
        .font_weight(FontWeight::MEDIUM)
        .active(move |part| part.bg(pressed))
        .child(icon.view(20.0, theme.text))
        .children(text)
}

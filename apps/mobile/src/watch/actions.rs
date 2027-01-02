use std::rc::Rc;

use ferristube_backend::{Word, word, word_or};
use ferristube_innertube::LikeStatus;
use ferristube_links_sys::{CAN_SHARE, share};
use ferristube_text as text;
use ferristube_tidy::Part;
use ferristube_ui::icons::Icon;
use ferristube_ui::like_motion::is_dark;
use ferristube_ui::theme::Theme;
use gpui::prelude::*;
use gpui::{
    App, Change, ClickEvent, ClipboardItem, Context, Div, FontWeight, Role, SharedString, Stateful, Window, changing,
    div, px,
};

use super::details::Details;
use super::{Watch, WatchEvent};
use crate::destination::Destination;
use crate::downloads::{DownloadList, can_download, download_entry};
use crate::letters::Grows;
use crate::motion::{JUMP, JUMP_SWELLS};
use crate::not_for_me::entries as wishes;
use crate::play_entries::play_entries;
use crate::press::Touchable;
use crate::sheet::{Entry, Menu};
use crate::tools::hides;
use crate::video::Video;

// What is drawn of an icon is 20 wide, and 41 lie between the middles of two.
const ICON: f32 = 22.0;
const PLACE: (f32, f32) = (41.0, 48.0);
const PILL: f32 = 32.0;

impl Watch {
    // Without words, at the end of the row that begins with the channel.
    pub(super) fn render_actions(&self, details: &Details, theme: &Theme, cx: &Context<Self>) -> Div {
        let (is_liked, is_disliked) =
            (details.like_status == LikeStatus::Liked, details.like_status == LikeStatus::Disliked);
        let rate = |wanted| cx.listener(move |this, _: &ClickEvent, _, cx| this.rate(wanted, cx));
        let jump = |of: LikeStatus| {
            let since = self.rated.filter(|(rating, _)| *rating == of)?.1;
            Some(Change { since, lasts: JUMP, swells: JUMP_SWELLS, ..Change::default() })
        };
        let thumb = if is_liked { Icon::Liked } else { Icon::Like }.view(ICON, theme.text);
        let thumb = match self.like_film(is_dark(theme), cx) {
            Some(film) => film.view(ICON, Icon::Like.view(ICON, theme.text), thumb),
            None => changing(thumb, jump(LikeStatus::Liked)).into_any_element(),
        };
        let like = place("like", word(Word::Like, cx), theme)
            .child(thumb)
            .aria_label(details.like_words.clone().unwrap_or_else(|| word(Word::Like, cx)))
            .aria_selected(is_liked)
            .on_click(rate(LikeStatus::Liked));
        let dislike_icon = if is_disliked { Icon::Disliked } else { Icon::Dislike };
        let dislike = icon("dislike", dislike_icon, word(Word::Dislike, cx), jump(LikeStatus::Disliked), theme)
            .aria_label(self.dislikes.as_ref().map_or_else(|| word(Word::Dislike, cx), |count| count.exact.clone()))
            .aria_selected(is_disliked)
            .on_click(rate(LikeStatus::Disliked))
            .children(
                self.dislikes
                    .as_ref()
                    .map(|count| div().text_size(px(12.0)).font_weight(FontWeight::MEDIUM).child(count.short.clone())),
            )
            .when(self.dislikes.is_some(), |dislike| dislike.w_auto().px(px(8.0)).gap(px(5.0)));
        let share = icon("share", Icon::Share, word(Word::Share, cx), None, theme)
            .on_click(cx.listener(|this, _, _, cx| this.share_this(cx)));
        div()
            .flex_none()
            .flex()
            .items_center()
            .when(!hides(Part::LikeButtons, cx), |row| row.child(like).child(dislike))
            .when(!hides(Part::ShareButton, cx), |row| row.child(share))
            .children(self.download_label(cx).map(|(shown, label)| {
                icon("download", shown, text::watch::DOWNLOAD.get(), None, theme)
                    .aria_label(label)
                    .on_click(cx.listener(|this, _, _, cx| this.ask_for_download(cx)))
            }))
            .child(
                icon(
                    "more",
                    Icon::MoreHorizontal,
                    word_or(Word::MoreActions, text::common::MORE.get(), cx),
                    None,
                    theme,
                )
                .on_click(cx.listener(|this, _, _, cx| this.offer_more(cx))),
            )
    }

    fn offer_more(&mut self, cx: &mut Context<Self>) {
        let Some(video) = self.video.clone() else { return };
        let mut entries = Vec::with_capacity(3);
        if !hides(Part::SaveButton, cx) {
            let (this, id) = (cx.weak_entity(), video.id.clone());
            let save = move |_: &mut Window, cx: &mut App| {
                let _ = this.update(cx, |this, cx| this.save(id.clone(), cx));
            };
            entries.push(Entry::new(Icon::Save, word(Word::SaveToPlaylist, cx), Rc::new(save)));
        }
        let (this, address) = (cx.weak_entity(), video.short_address());
        let copy = move |_: &mut Window, cx: &mut App| {
            cx.write_to_clipboard(ClipboardItem::new_string(address.clone()));
            let _ = this.update(cx, |_, cx| cx.emit(WatchEvent::Say(text::common::LINK_COPIED.get().into())));
        };
        entries.push(Entry::new(Icon::Copy, text::common::COPY_LINK.get(), Rc::new(copy)));
        if self.can_report {
            let this = cx.weak_entity();
            let to = Destination::Outside(format!("https://www.youtube.com/watch?v={}", video.id));
            let report = move |_: &mut Window, cx: &mut App| {
                let _ = this.update(cx, |_, cx| cx.emit(WatchEvent::Go(to.clone())));
            };
            entries.push(
                Entry::new(Icon::ReportHistory, word(Word::Report, cx), Rc::new(report))
                    .set_to(text::watch::ON_WEBSITE.get()),
            );
        }
        cx.emit(WatchEvent::Menu(Menu { entries, ..Menu::default() }));
    }

    // The same words as in `DownloadList::label`, which it's compared to.
    fn download_label(&self, cx: &App) -> Option<(Icon, SharedString)> {
        let video = self.video.as_ref()?;
        let can = video.is_download || (can_download(video) && !hides(Part::DownloadButton, cx));
        self.download.clone().filter(|_| can)
    }

    fn ask_for_download(&mut self, cx: &mut Context<Self>) {
        if let Some(video) = self.video.clone() {
            let title = self.title().unwrap_or_else(|| video.title.clone());
            let video = Rc::new(Video { title, ..video.as_ref().clone() });
            DownloadList::of(cx).update(cx, |list, cx| list.ask(&video, cx));
        }
    }

    pub(super) fn render_download(&self, theme: &Theme, cx: &Context<Self>) -> Option<Stateful<Div>> {
        let (icon, label) = self.download_label(cx)?;
        let button =
            part("download", icon, text::watch::DOWNLOAD.get(), Some(label), theme).rounded_full().bg(theme.chip);
        Some(button.on_click(cx.listener(|this, _, _, cx| this.ask_for_download(cx))))
    }

    pub fn share_this(&mut self, cx: &mut Context<Self>) {
        if let Some(video) = &self.video {
            let (title, address) = (self.title().unwrap_or_else(|| video.title.clone()), video.short_address());
            if CAN_SHARE {
                if let Err(error) = share(Some(&title), &address) {
                    log::warn!("sharing: {error:#}");
                    cx.emit(WatchEvent::Say(text::watch::SHARE_FAILED.get().into()));
                }
            } else {
                cx.write_to_clipboard(ClipboardItem::new_string(address));
                cx.emit(WatchEvent::Say(text::common::LINK_COPIED.get().into()));
            }
        }
    }

    // For a related video.
    pub(super) fn offer(&mut self, video: &Rc<Video>, cx: &mut Context<Self>) {
        let this = cx.weak_entity();
        let copied = video.clone();
        let copy = Rc::new(move |_: &mut Window, cx: &mut App| {
            cx.write_to_clipboard(ClipboardItem::new_string(copied.short_address()));
            let _ = this.update(cx, |_, cx| cx.emit(WatchEvent::Say(text::common::LINK_COPIED.get().into())));
        });
        let mut entries = play_entries(video, cx);
        if CAN_SHARE {
            let (this, shared) = (cx.weak_entity(), video.clone());
            entries.push(Entry::new(
                Icon::Share,
                word(Word::Share, cx),
                Rc::new(move |_, cx| {
                    if let Err(error) = share(Some(&shared.title), &shared.short_address()) {
                        log::warn!("sharing: {error:#}");
                        let trouble = WatchEvent::Say(text::watch::SHARE_FAILED.get().into());
                        let _ = this.update(cx, |_, cx| cx.emit(trouble));
                    }
                }),
            ));
        }
        let (this, id) = (cx.weak_entity(), video.id.clone());
        let save = move |_: &mut Window, cx: &mut App| {
            let _ = this.update(cx, |this, cx| this.save(id.clone(), cx));
        };
        entries.push(Entry::new(Icon::Save, word(Word::SaveToPlaylist, cx), Rc::new(save)));
        entries.extend(download_entry(video, cx));
        entries.push(Entry::new(Icon::Copy, text::common::COPY_LINK.get(), copy));
        entries.extend(wishes(video, &Self::follows_wishes(cx), cx));
        cx.emit(WatchEvent::Menu(Menu { entries, ..Menu::default() }));
    }
}

pub fn pill(id: &'static str, label: &'static str, theme: &Theme) -> Stateful<Div> {
    shape(id, label, theme).child(label)
}

fn shape(id: &'static str, label: &'static str, theme: &Theme) -> Stateful<Div> {
    div()
        .id(id)
        .role(Role::Button)
        .aria_label(label)
        .flex_none()
        .tall(PILL)
        .px(px(12.0))
        .flex()
        .items_center()
        .rounded_full()
        .bg(theme.chip)
        .text_size(px(12.0))
        .font_weight(FontWeight::MEDIUM)
        .lights_up(theme)
}

fn part(id: &'static str, icon: Icon, label: &'static str, text: Option<SharedString>, theme: &Theme) -> Stateful<Div> {
    shape(id, label, theme).gap(px(6.0)).child(icon.view(20.0, theme.text)).children(text)
}

fn icon(
    id: &'static str,
    icon: Icon,
    label: impl Into<SharedString>,
    change: Option<Change>,
    theme: &Theme,
) -> Stateful<Div> {
    place(id, label, theme).child(changing(icon.view(ICON, theme.text), change))
}

fn place(id: &'static str, label: impl Into<SharedString>, theme: &Theme) -> Stateful<Div> {
    let (width, height) = PLACE;
    div()
        .id(id)
        .role(Role::Button)
        .aria_label(label)
        .flex_none()
        .w(px(width))
        .h(px(height))
        .flex()
        .items_center()
        .justify_center()
        .rounded_full()
        .lights_up(theme)
}

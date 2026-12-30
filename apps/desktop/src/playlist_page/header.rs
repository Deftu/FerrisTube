use ferristube_innertube::{DetailsChange, Playlist, PlaylistRights, Step};
use gpui::prelude::*;
use gpui::{
    App, Background, ClickEvent, Context, Div, FontWeight, ImageSource, MouseButton, MouseDownEvent, ObjectFit, Rgba,
    SharedString, Stateful, Window, div, img, linear_color_stop, linear_gradient, px, rgb, rgba,
};

use super::{FADE_FROM, MARGIN, PANEL, PlaylistPage};
use crate::buttons::BUTTON;
use crate::cards::{VIDEO_ASPECT, avatar, channel_name, channel_picture, hides_counts};
use crate::cleanup_page::ListName;
use crate::context_menu::ContextMenu;
use crate::downloads::{ListOrder, PlaylistOrder};
use crate::fonts::Headline;
use crate::form::focusable;
use crate::guide::page_width;
use crate::icons::Icon;
use crate::navigation::{PageEvent, Place};
use crate::placeholder::{bar, block};
use crate::playlist_form::describe;
use crate::streamer::is_hidden_channel;
use crate::theme::{Theme, black};
use crate::tooltip::tooltip;

const PICTURE_ABOVE: f32 = 240.0;
const PICTURE_RADIUS: f32 = 8.0;
const BUTTONS: f32 = 200.0;
const PICTURE: &str = "playlist-picture";

#[derive(Clone)]
pub struct Header {
    pub title: SharedString,
    owner: Option<SharedString>,
    owner_id: Option<SharedString>,
    owner_avatar: Option<ImageSource>,
    // As they came, before anything was removed.
    all_details: Option<SharedString>,
    details: Option<SharedString>,
    details_without_views: Option<SharedString>,
    description: Option<SharedString>,
    picture: Option<ImageSource>,
    // From the picture. YouTube chooses it.
    color: Option<Rgba>,
    pub shuffle: Option<Step>,
    pub rights: PlaylistRights,
}

impl From<Playlist> for Header {
    fn from(playlist: Playlist) -> Self {
        let details = playlist.details.map(SharedString::from);
        Self {
            title: playlist.title.into(),
            owner: playlist.owner.map(Into::into),
            owner_id: playlist.owner_id.map(Into::into),
            owner_avatar: playlist.owner_avatar.map(Into::into),
            details_without_views: details.as_deref().map(without_views),
            all_details: details.clone(),
            details,
            description: playlist.description.map(Into::into),
            picture: playlist.thumbnail.map(Into::into),
            color: playlist.color.map(rgb),
            shuffle: playlist.shuffle,
            rights: playlist.rights,
        }
    }
}

impl Header {
    pub fn change(&mut self, change: &DetailsChange) {
        if let Some(title) = &change.title {
            self.title = title.clone().into();
        }
        if let Some(description) = &change.description {
            self.description = (!description.is_empty()).then(|| description.clone().into());
            self.rights.description.clone_from(description);
        }
        self.rights.privacy = change.privacy.or(self.rights.privacy);
    }

    // The colours of what is on the panel. A coloured one looks the same on a dark and a light page.
    pub fn ink(&self, theme: &Theme) -> Theme {
        if self.color.is_none() {
            return theme.clone();
        }
        Theme {
            text: rgb(0xffffff),
            text_secondary: rgba(0xffffffb3),
            chip: rgba(0xffffff1a),
            chip_hover: rgba(0xffffff33),
            inverse: rgb(0xffffff),
            inverse_text: rgb(0x000000),
            ..theme.clone()
        }
    }

    pub fn background(&self, theme: &Theme, is_tall: bool) -> Background {
        let Some(color) = self.color else { return theme.chip.into() };
        let is_light = theme.background.r > 0.5;
        if is_light || !is_tall {
            return color.into();
        }
        // Over the page, a colour that goes away ends in the page's own.
        let end = if theme.see_through > 0.0 { Rgba { a: 0.0, ..color } } else { theme.background };
        linear_gradient(180.0, linear_color_stop(color, FADE_FROM), linear_color_stop(end, 1.0))
    }

    pub fn count_removed(&mut self, removed: usize) {
        self.details = self.all_details.as_deref().map(|details| without_videos(details, removed).into());
        self.details_without_views = self.details.as_deref().map(without_views);
    }
}

// The views are the second number, after the videos. English has words for the case that one is missing.
fn without_views(details: &str) -> SharedString {
    let has_word = |part: &str| part.ends_with(" views") || part.ends_with(" view");
    let mut parts: Vec<_> = details.split(" • ").collect();
    let numbers = parts.iter().enumerate().filter(|(_, part)| part.contains(char::is_numeric));
    let second = numbers.map(|(index, _)| index).nth(1);
    let is_english = parts.iter().any(|part| [" video", " videos"].iter().any(|word| part.ends_with(word)));
    let views = parts.iter().position(|part| has_word(part)).or(second.filter(|_| !is_english));
    if let Some(views) = views {
        parts.remove(views);
    }
    parts.join(" • ").into()
}

// "12 videos • 3 views" with fewer videos. In another language it stays as it is.
fn without_videos(details: &str, removed: usize) -> String {
    let part = |part: &str| {
        let count = part.strip_suffix(" videos").or_else(|| part.strip_suffix(" video"))?;
        let count = count.replace(',', "").parse::<usize>().ok()?.saturating_sub(removed);
        Some(match count {
            0 => "No videos".to_owned(),
            1 => "1 video".to_owned(),
            count => format!("{} videos", grouped(count)),
        })
    };
    let parts = details.split(" • ").map(|text| part(text).unwrap_or_else(|| text.to_owned()));
    parts.collect::<Vec<_>>().join(" • ")
}

fn grouped(count: usize) -> String {
    let digits = count.to_string();
    let first = digits.len() % 3;
    let mut text = digits[..first].to_owned();
    for start in (first..digits.len()).step_by(3) {
        if !text.is_empty() {
            text.push(',');
        }
        text.push_str(&digits[start..start + 3]);
    }
    text
}

pub(super) fn placeholder(is_tall: bool, theme: &Theme) -> Div {
    let width = if is_tall { PANEL - 2.0 * MARGIN } else { PICTURE_ABOVE };
    let title = if is_tall { 38.0 } else { 32.0 };
    let text = div()
        .flex()
        .flex_col()
        .flex_1()
        .min_w_0()
        .gap(px(2.0))
        .child(bar(0.8, title - 12.0, title, theme))
        .child(bar(0.4, 12.0, 24.0, theme))
        .child(bar(0.6, 12.0, 18.0, theme))
        .child(div().pt(px(10.0)).child(block(BUTTONS, BUTTON, BUTTON / 2.0, theme)))
        .child(div().pt_3().child(bar(0.5, 12.0, 18.0, theme)).child(bar(0.3, 12.0, 18.0, theme)));
    let picture = block(width, width / VIDEO_ASPECT, PICTURE_RADIUS, theme);
    div().flex().gap(px(MARGIN)).when(is_tall, |header| header.flex_col().gap_4()).child(picture).child(text)
}

impl PlaylistPage {
    pub(super) fn render_header(
        &self,
        header: &Header,
        is_tall: bool,
        theme: &Theme,
        window: &Window,
        cx: &Context<Self>,
    ) -> Div {
        let width = if is_tall { PANEL - 2.0 * MARGIN } else { PICTURE_ABOVE };
        let text_width = if is_tall { width } else { page_width(window, cx) - PICTURE_ABOVE - 5.0 * MARGIN };
        let picture = div()
            .id("play-picture")
            .flex_none()
            .w(px(width))
            .h(px(width / VIDEO_ASPECT))
            .group(PICTURE)
            .relative()
            .rounded(px(PICTURE_RADIUS))
            .bg(theme.chip)
            .cursor_pointer()
            .on_click(cx.listener(|this, _, _, cx| this.play_all(cx)))
            .children(
                header
                    .picture
                    .clone()
                    .map(|source| img(source).size_full().rounded(px(PICTURE_RADIUS)).object_fit(ObjectFit::Cover)),
            )
            .child(
                div()
                    .absolute()
                    .inset_0()
                    .flex()
                    .items_center()
                    .justify_center()
                    .gap_2()
                    .rounded(px(PICTURE_RADIUS))
                    .bg(black(0.6))
                    .text_color(rgb(0xffffff))
                    .text_size(px(14.0))
                    .font_weight(FontWeight::MEDIUM)
                    .invisible()
                    .group_hover(PICTURE, |style| style.visible())
                    .child(Icon::Play.view(24.0, rgb(0xffffff)))
                    .child("Play all"),
            );
        let title = div()
            .text_size(px(if is_tall { 28.0 } else { 24.0 }))
            .line_height(px(if is_tall { 38.0 } else { 32.0 }))
            .headline()
            .on_mouse_down(MouseButton::Right, copies(header.title.clone(), cx))
            .child(header.title.clone());
        let details = if hides_counts(cx) { &header.details_without_views } else { &header.details }.as_ref();
        let privacy = header.rights.privacy.filter(|_| header.rights.can_edit).map(|privacy| {
            let (icon, name, _) = describe(privacy);
            div()
                .flex()
                .items_center()
                .gap_1()
                .text_color(theme.text_secondary)
                .child(icon.view(16.0, theme.text_secondary))
                .child(name)
        });
        let hover = theme.chip_hover;
        let clean_up = button("clean-up", theme)
            .child("Clean up")
            .bg(theme.chip)
            .hover(move |style| style.bg(hover))
            .on_click(cx.listener(|_, _, _, cx| cx.emit(PageEvent::Go(Place::Cleanup(ListName::WatchLater)))));
        let text = div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .gap(px(2.0))
            .text_size(px(12.0))
            .line_height(px(18.0))
            .child(title)
            .children(header.owner.as_ref().map(|owner| render_owner(owner, header, theme, cx)))
            .children(privacy)
            .children(details.cloned().map(|details| div().text_color(theme.text_secondary).child(details)))
            .child(self.render_buttons(header, is_tall, theme, cx).pt(px(10.0)))
            .when(self.id == "WL", |text| {
                text.child(div().flex().pt(px(6.0)).child(clean_up.when(is_tall, |button| button.flex_1())))
            })
            .children(
                header.description.as_ref().map(|text| self.render_description(text, text_width, theme, window, cx)),
            );
        div().flex().gap(px(MARGIN)).when(is_tall, |header| header.flex_col().gap_4()).child(picture).child(text)
    }

    fn render_buttons(&self, header: &Header, is_tall: bool, theme: &Theme, cx: &Context<Self>) -> Div {
        let ring = theme.link;
        let play = button("play-all", theme)
            .child(Icon::Play.view(24.0, theme.inverse_text))
            .child("Play all")
            .bg(theme.inverse)
            .text_color(theme.inverse_text)
            .hover(|style| style.opacity(0.9))
            .focus_visible(move |style| style.border_color(ring))
            .on_click(cx.listener(|this, _, _, cx| this.play_all(cx)));
        // A tooltip would lie on top of what its own button opened.
        let is_covered = self.form.read(cx).look(cx).is_some() || self.menu.read(cx).is_shown() || self.is_sharing(cx);
        let round_button = |id, icon, label| round_button(id, icon, label, !is_covered, theme);
        let edit = round_button("edit", Icon::Edit, "Edit playlist")
            .on_click(cx.listener(|this, _, window, cx| this.edit_details(window, cx)));
        let download = round_button("download-playlist", Icon::Download, "Download")
            .on_click(cx.listener(|this, _, _, cx| this.download(cx)));
        let save = header.rights.is_saved.map(|is_saved| {
            let (icon, label) =
                if is_saved { (Icon::Saved, "Remove from Library") } else { (Icon::Save, "Save playlist") };
            round_button("save-playlist", icon, label)
                .on_click(cx.listener(move |this, _, _, cx| this.set_saved(!is_saved, cx)))
        });
        let share = round_button("share-playlist", Icon::Share, "Share")
            .on_click(cx.listener(|this, _, window, cx| this.share(window, cx)));
        let more = round_button("playlist-more", Icon::More, "More actions").on_click(cx.listener(
            |this, event: &ClickEvent, window, cx| {
                this.open_page_menu(event.position(), window, cx);
            },
        ));
        div()
            .flex()
            .flex_wrap()
            .gap_2()
            .when(!self.rows.is_empty(), |buttons| buttons.child(play.when(is_tall, |button| button.flex_1())))
            .child(
                div()
                    .flex()
                    .gap_2()
                    .when(header.rights.can_edit, |buttons| buttons.child(edit))
                    .children(save)
                    .when(self.can_share(), |buttons| buttons.child(share))
                    .when(!self.rows.is_empty(), |buttons| buttons.child(download))
                    .child(more),
            )
    }

    fn download(&self, cx: &mut Context<Self>) {
        let Some(header) = &self.header else { return };
        let mut order = PlaylistOrder {
            id: self.id.clone(),
            title: header.title.clone(),
            videos: Vec::new(),
            live: 0,
            unavailable: 0,
            next: self.next.clone(),
        };
        self.rows.iter().for_each(|row| order.push(&(&row.video).into()));
        cx.emit(PageEvent::Download(ListOrder::Playlist(order)));
    }
}

fn render_owner(owner: &SharedString, header: &Header, theme: &Theme, cx: &Context<PlaylistPage>) -> Div {
    let id = header.owner_id.clone();
    div()
        .flex()
        .items_center()
        .gap_2()
        .h(px(32.0))
        .text_color(theme.text)
        .children(channel_picture(header.owner_avatar.as_ref(), cx).map(|image| {
            let is_hidden = is_hidden_channel(header.owner_id.as_ref(), cx);
            avatar((!is_hidden).then_some(image), 24.0, theme)
        }))
        .child(channel_name(owner, header.owner_id.as_ref(), false, theme, cx))
        .when_some(id, |row, id| {
            row.cursor_pointer().on_mouse_down(
                MouseButton::Right,
                cx.listener(move |_, event: &MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                    cx.emit(PageEvent::Menu(ContextMenu::channel(event.position, &id)));
                }),
            )
        })
}

pub fn copies(
    text: SharedString,
    cx: &Context<PlaylistPage>,
) -> impl Fn(&MouseDownEvent, &mut Window, &mut App) + 'static {
    cx.listener(move |_, event: &MouseDownEvent, _, cx| {
        cx.stop_propagation();
        cx.emit(PageEvent::Menu(ContextMenu::text(event.position, text.to_string())));
    })
}

fn button(id: &'static str, theme: &Theme) -> Stateful<Div> {
    focusable(id, theme)
        .h(px(40.0))
        .px_4()
        .flex()
        .items_center()
        .justify_center()
        .gap_2()
        .rounded_full()
        .text_size(px(14.0))
        .font_weight(FontWeight::MEDIUM)
}

fn round_button(id: &'static str, icon: Icon, label: &'static str, has_tooltip: bool, theme: &Theme) -> Stateful<Div> {
    let hover = theme.chip_hover;
    button(id, theme)
        .w(px(40.0))
        .px_0()
        .bg(theme.chip)
        .hover(move |style| style.bg(hover))
        .aria_label(label)
        .when(has_tooltip, |button| button.tooltip(tooltip(label)))
        .child(icon.view(24.0, theme.text))
}

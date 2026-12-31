use std::sync::Arc;

use ferristube_innertube::{ChatAuthor, ChatBadgeKind, ChatColors, ChatEntry, ChatItem, ChatItemKind};
use gpui::prelude::*;
use gpui::{AnyElement, Div, FontStyle, FontWeight, HighlightStyle, Hsla, ObjectFit, SharedString, div, img, px, rgb};

use super::{Line, LineBuilder, Paint, Picture};
use crate::argb::color;
use crate::icons::Icon;
use crate::rich_text::OnOpen;
use crate::theme::{Theme, black};

const SIDE: f32 = 16.0;
const AVATAR: f32 = 24.0;
const CARD_AVATAR: f32 = 40.0;
const STICKER: f32 = 72.0;
const RADIUS: f32 = 8.0;
const OWNER: u32 = 0xffd600;
const MODERATOR: u32 = 0x5e84f1;
const MEMBER: [u32; 2] = [0x2ba640, 0x107516];
const MEMBER_HEADER: u32 = 0xff0a8043;
const MEMBER_BODY: u32 = 0xff0f9d58;
const MEMBER_TEXT: u32 = 0xffffffff;

// One entry of the chat, ready to be drawn.
pub struct Row {
    pub item: Arc<ChatItem>,
    deleted: Option<Arc<str>>,
    avatar: Option<SharedString>,
    // The message with its author, or the author of a card.
    line: Line,
    // What a card has below its author.
    note: Option<SharedString>,
    headline: Option<Line>,
    body: Option<Line>,
    picture: Option<SharedString>,
    colors: Option<ChatColors>,
}

fn is_dark(theme: &Theme) -> bool {
    theme.background.r < 0.5
}

pub fn name_style(author: &ChatAuthor, theme: &Theme) -> HighlightStyle {
    let [dark, light] = MEMBER;
    let (color, background): (Hsla, _) = if author.has(ChatBadgeKind::Owner) {
        (black(0.87), Some(rgb(OWNER).into()))
    } else if author.has(ChatBadgeKind::Moderator) {
        (rgb(MODERATOR).into(), None)
    } else if author.has(ChatBadgeKind::Member) {
        (rgb(if is_dark(theme) { dark } else { light }).into(), None)
    } else {
        (theme.text_secondary.into(), None)
    };
    HighlightStyle {
        color: Some(color),
        background_color: background,
        font_weight: Some(FontWeight::MEDIUM),
        ..HighlightStyle::default()
    }
}

pub fn add_author(line: &mut LineBuilder, author: &ChatAuthor, style: HighlightStyle, theme: &Theme) {
    if style.background_color.is_some() {
        line.text(&format!("\u{a0}{}\u{a0}", author.name), style);
    } else {
        line.text(&author.name, style);
    }
    let icon_color = style.color.filter(|_| style.background_color.is_none());
    for badge in &author.badges {
        let icon = match (badge.kind, &badge.picture) {
            (ChatBadgeKind::Owner, _) => continue,
            (ChatBadgeKind::Moderator, _) => Picture::Icon(Icon::Moderator, rgb(MODERATOR).into()),
            (ChatBadgeKind::Verified, _) => {
                Picture::Icon(Icon::Verified, icon_color.unwrap_or(theme.text_secondary.into()))
            }
            (ChatBadgeKind::Member, Some(picture)) => Picture::Badge(picture.clone().into()),
            (ChatBadgeKind::Member, None) => {
                let [dark, light] = MEMBER;
                Picture::Icon(Icon::Memberships, rgb(if is_dark(theme) { dark } else { light }).into())
            }
        };
        line.text("\u{a0}", HighlightStyle::default()).picture(icon);
    }
}

fn member_colors() -> ChatColors {
    let (header_text, body_text, author) = (MEMBER_TEXT, MEMBER_TEXT, MEMBER_TEXT);
    ChatColors { header: MEMBER_HEADER, header_text, body: MEMBER_BODY, body_text, author }
}

impl Row {
    pub fn new(entry: &ChatEntry, paint: &Paint) -> Self {
        Self::read(entry.item.clone(), entry.deleted.clone(), paint)
    }

    pub fn of(item: Arc<ChatItem>, paint: &Paint) -> Self {
        Self::read(item, None, paint)
    }

    // A tap on it can also be for one of them.
    pub fn has_links(&self) -> bool {
        [Some(&self.line), self.headline.as_ref(), self.body.as_ref()].into_iter().flatten().any(Line::has_links)
    }

    pub fn is_of(&self, entry: &ChatEntry) -> bool {
        Arc::ptr_eq(&self.item, &entry.item) && self.deleted == entry.deleted
    }

    fn read(original: Arc<ChatItem>, deleted: Option<Arc<str>>, paint: &Paint) -> Self {
        let (theme, item) = (&paint.theme, paint.disguise(&original));
        let link: Hsla = theme.link.into();
        let quiet = HighlightStyle {
            color: Some(theme.text_secondary.into()),
            font_style: Some(FontStyle::Italic),
            ..HighlightStyle::default()
        };
        let mut line = LineBuilder::default();
        if let Some(time) = item.time.clone().or_else(|| paint.time_of(&item)) {
            line.text(&format!("{time}  "), HighlightStyle::color(theme.text_secondary.into()));
        }
        let mut row = Self {
            item: original,
            deleted: deleted.clone(),
            avatar: item.author.as_ref().and_then(|author| author.avatar.clone()).map(Into::into),
            line: Line::default(),
            note: None,
            headline: None,
            body: None,
            picture: None,
            colors: None,
        };
        let plain = |text| Some(Line::plain(text, link)).filter(|line| !line.is_empty());
        let removed = || {
            let deleted = deleted.as_deref()?;
            Some(LineBuilder::default().text(deleted, HighlightStyle::color(gpui::white().opacity(0.7))).build())
        };
        match &item.kind {
            ChatItemKind::Message(message) => {
                if let Some(author) = &item.author {
                    add_author(&mut line, author, name_style(author, theme), theme);
                    line.text("  ", HighlightStyle::default());
                }
                match &deleted {
                    Some(notice) => line.text(notice, quiet),
                    None => line.chat_text(message, HighlightStyle::default(), link),
                };
            }
            ChatItemKind::GiftReceived(message) => {
                if let Some(author) = &item.author {
                    add_author(&mut line, author, name_style(author, theme), theme);
                    line.text("  ", HighlightStyle::default());
                }
                line.chat_text(message, quiet, link);
            }
            ChatItemKind::SuperChat { amount, message, colors } => {
                row.add_card(&item, &mut line, *colors, theme);
                row.note = Some(amount.clone().into());
                row.body = removed().or_else(|| plain(message));
            }
            ChatItemKind::SuperSticker { amount, picture, label, colors } => {
                row.add_card(&item, &mut line, *colors, theme);
                row.note = Some(amount.clone().into());
                row.picture = picture.clone().filter(|_| deleted.is_none()).map(Into::into);
                if row.picture.is_none() {
                    let label = || Some(LineBuilder::default().text(label, HighlightStyle::default()).build());
                    row.body = removed().or_else(label).filter(|line| !line.is_empty());
                }
            }
            ChatItemKind::Member { milestone, headline, message } => {
                row.add_card(&item, &mut line, member_colors(), theme);
                let first = milestone.as_ref().unwrap_or(headline);
                row.headline = plain(first);
                row.note =
                    milestone.is_some().then(|| headline.plain().into()).filter(|note: &SharedString| !note.is_empty());
                row.body = removed().or_else(|| message.as_ref().and_then(plain));
            }
            ChatItemKind::GiftPurchase { headline, picture } => {
                row.add_card(&item, &mut line, member_colors(), theme);
                row.headline = plain(headline);
                row.picture = picture.clone().map(Into::into);
            }
            ChatItemKind::Notice { text, detail, .. } => {
                line.chat_text(text, HighlightStyle::color(theme.text_secondary.into()), link);
                row.body = detail.as_ref().and_then(plain);
            }
        }
        row.line = line.build();
        row
    }

    fn add_card(&mut self, item: &ChatItem, line: &mut LineBuilder, colors: ChatColors, theme: &Theme) {
        self.colors = Some(colors);
        if let Some(author) = &item.author {
            let style = HighlightStyle {
                color: Some(color(colors.author).into()),
                font_weight: Some(FontWeight::MEDIUM),
                ..HighlightStyle::default()
            };
            // On a card, only the message has the colours of its author.
            let plain = ChatAuthor { badges: Vec::new(), ..author.clone() };
            add_author(line, &plain, style, theme);
        }
    }

    pub fn view(&self, index: usize, theme: &Theme, on_open: &OnOpen) -> AnyElement {
        if let Some(colors) = self.colors {
            return div().w_full().px(px(SIDE)).py_1().child(self.card(index, colors, on_open)).into_any_element();
        }
        if matches!(self.item.kind, ChatItemKind::Notice { .. }) {
            return self.notice(index, theme, on_open).into_any_element();
        }
        div()
            .w_full()
            .px(px(SIDE))
            .py_1()
            .flex()
            .items_start()
            .gap_3()
            .child(avatar(self.avatar.clone(), AVATAR, theme.chip.into()))
            .child(div().flex_1().min_w_0().pt(px(2.0)).child(self.line.view(("chat-line", index), on_open)))
            .into_any_element()
    }

    fn card(&self, index: usize, colors: ChatColors, on_open: &OnOpen) -> Div {
        let sticker = self
            .picture
            .clone()
            .map(|picture| img(picture).flex_none().size(px(STICKER)).object_fit(ObjectFit::Contain));
        let radius = px(RADIUS);
        let header = div()
            .w_full()
            .rounded_t(radius)
            .when(self.body.is_none(), |header| header.rounded_b(radius))
            .px_4()
            .py_2()
            .flex()
            .items_center()
            .gap_4()
            .bg(color(colors.header))
            .text_color(color(colors.header_text))
            .child(avatar(self.avatar.clone(), CARD_AVATAR, black(0.2)))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(self.line.view(("chat-author", index), on_open))
                    .children(
                        self.headline
                            .as_ref()
                            .map(|line| line.view(("chat-headline", index), on_open).font_weight(FontWeight::MEDIUM)),
                    )
                    .children(self.note.clone().map(|note| div().font_weight(FontWeight::MEDIUM).child(note))),
            )
            .children(sticker);
        let body = self.body.as_ref().map(|body| {
            div()
                .w_full()
                .px_4()
                .py_2()
                .rounded_b(radius)
                .bg(color(colors.body))
                .text_color(color(colors.body_text))
                .child(body.view(("chat-body", index), on_open))
        });
        div().w_full().child(header).children(body)
    }

    fn notice(&self, index: usize, theme: &Theme, on_open: &OnOpen) -> Div {
        let ChatItemKind::Notice { icon, .. } = &self.item.kind else { return div() };
        let icon = match icon.as_deref() {
            Some("YOUTUBE_ROUND" | "YOUTUBE") => Icon::YouTube,
            Some("SLOW_MODE" | "TIMER" | "HOURGLASS") => Icon::SleepTimer,
            Some("SPONSORSHIPS" | "MEMBERSHIPS" | "MEMBERS_ONLY_MODE") => Icon::Memberships,
            _ => Icon::Info,
        };
        div().w_full().px(px(SIDE)).py_1().child(
            div()
                .w_full()
                .p_3()
                .flex()
                .items_start()
                .gap_3()
                .rounded(px(RADIUS))
                .bg(theme.chip)
                .child(icon.view(20.0, theme.text_secondary))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(self.line.view(("chat-notice", index), on_open))
                        .children(self.body.as_ref().map(|body| body.view(("chat-detail", index), on_open))),
                ),
        )
    }
}

pub fn avatar(url: Option<SharedString>, size: f32, empty: Hsla) -> Div {
    let picture = |url| img(url).size_full().rounded_full().object_fit(ObjectFit::Cover);
    div().size(px(size)).flex_none().rounded_full().bg(empty).children(url.map(picture))
}

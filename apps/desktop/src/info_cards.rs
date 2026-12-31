use std::cell::{Cell, RefCell};

use ferristube_innertube::{InfoCard, InfoCards as FoundCards, InfoLink, Target, Teaser as FoundTeaser};
use ferristube_tidy::Part;
use gpui::prelude::*;
use gpui::{
    AnyElement, App, Context, Div, EventEmitter, FontWeight, ImageSource, MouseButton, MouseDownEvent, ObjectFit,
    SharedString, div, img, px,
};

use crate::browser::open_in_browser;
use crate::card_list::{Sieve, Spot, is_sifted_out};
use crate::card_margin::Margin;
use crate::cards::{CardView, SMALL_RADIUS, card_frame, channel_name, hides_counts};
use crate::extensions::{Extensions, hides};
use crate::form::focusable;
use crate::icons::Icon;
use crate::navigation::{PageEvent, Place};
use crate::rich_text::link_menu;
use crate::theme::Theme;

const PICTURE: f32 = 112.0;
const PICTURE_HEIGHT: f32 = 63.0;
const LINE: f32 = 18.0;
// One bit each says which ones are hidden. Channels can add five.
const MOST: usize = 32;

// What the channel recommends with its video. The player, the panel and the description show the same ones.
pub struct InfoCards {
    title: Option<SharedString>,
    entries: Vec<Entry>,
    teasers: Vec<Teaser>,
    sieve: RefCell<Sieve>,
    hidden: Cell<u32>,
}

enum Entry {
    Card(Box<CardView>),
    Link(LinkCard),
}

struct LinkCard {
    title: SharedString,
    subtitle: Option<SharedString>,
    picture: Option<ImageSource>,
    target: Target,
}

pub struct Teaser {
    text: SharedString,
    pub avatar: Option<ImageSource>,
    // In seconds.
    start: f64,
    end: f64,
    // The card with the same title.
    card: Option<usize>,
}

impl Default for InfoCards {
    fn default() -> Self {
        FoundCards::default().into()
    }
}

impl From<FoundCards> for InfoCards {
    fn from(found: FoundCards) -> Self {
        let entries: Vec<_> = found.cards.into_iter().take(MOST).map(Entry::from).collect();
        let teaser = |teaser: FoundTeaser| Teaser {
            card: entries.iter().position(|entry| entry.title().is_some_and(|title| **title == *teaser.text)),
            text: teaser.text.into(),
            avatar: teaser.avatar.map(Into::into),
            start: teaser.start,
            end: teaser.start + teaser.length,
        };
        Self {
            title: found.title.map(Into::into),
            teasers: found.teasers.into_iter().map(teaser).collect(),
            entries,
            sieve: RefCell::new(Sieve::new(Spot::Related)),
            hidden: Cell::new(0),
        }
    }
}

impl From<InfoCard> for Entry {
    fn from(card: InfoCard) -> Self {
        match card {
            InfoCard::Card(card) => Self::Card(Box::new((*card).into())),
            InfoCard::Link(InfoLink { title, subtitle, picture, target }) => Self::Link(LinkCard {
                title: title.into(),
                subtitle: subtitle.map(Into::into),
                picture: picture.map(Into::into),
                target,
            }),
        }
    }
}

impl Entry {
    fn title(&self) -> Option<&SharedString> {
        match self {
            Self::Card(card) => match &**card {
                CardView::Video(video) => Some(&video.title),
                CardView::Playlist(playlist) => Some(&playlist.title),
                _ => None,
            },
            Self::Link(link) => Some(&link.title),
        }
    }
}

impl InfoCards {
    // "More from Linkin Park"
    pub fn title(&self) -> Option<&SharedString> {
        self.title.as_ref()
    }

    // The user can hide some of them, like other videos.
    fn hidden(&self, cx: &App) -> u32 {
        let mut sieve = self.sieve.borrow_mut();
        if sieve.renew(cx.global::<Extensions>().tidy()) {
            let is_hidden = |entry: &Entry| matches!(entry, Entry::Card(card) if is_sifted_out(&sieve, card, false));
            let entries = self.entries.iter().enumerate().filter(|(_, entry)| is_hidden(entry));
            self.hidden.set(entries.fold(0, |hidden, (index, _)| hidden | 1 << index));
        }
        self.hidden.get()
    }

    fn shown(&self, cx: &App) -> impl Iterator<Item = (usize, &Entry)> {
        let hidden = self.hidden(cx);
        self.entries.iter().enumerate().filter(move |(index, _)| hidden & 1 << index == 0)
    }

    pub fn is_empty(&self, cx: &App) -> bool {
        self.shown(cx).next().is_none()
    }

    // Whether the player has a button for them.
    pub fn are_on_player(&self, cx: &App) -> bool {
        self.title.is_some() && !hides(Part::InfoCards, cx) && !self.is_empty(cx)
    }

    // The one for this moment of the video.
    pub fn teaser_at(&self, position: f64, cx: &App) -> Option<usize> {
        let is_due = |teaser: &Teaser| (teaser.start..teaser.end).contains(&position);
        let index = self.teasers.iter().position(is_due)?;
        let is_hidden = self.teasers[index].card.is_some_and(|card| self.hidden(cx) & 1 << card != 0);
        (!is_hidden).then_some(index)
    }

    pub fn teaser(&self, index: usize) -> Option<&Teaser> {
        self.teasers.get(index)
    }

    // An extension can have another title for the video.
    pub fn teaser_text(&self, teaser: &Teaser, cx: &App) -> SharedString {
        match teaser.card.and_then(|card| self.entries.get(card)) {
            Some(Entry::Card(card)) => match &**card {
                CardView::Video(video) => video.look(cx).0,
                _ => teaser.text.clone(),
            },
            _ => teaser.text.clone(),
        }
    }

    pub fn rows<T: EventEmitter<PageEvent>>(&self, theme: &Theme, cx: &Context<T>) -> impl Iterator<Item = AnyElement> {
        self.shown(cx).map(|(index, entry)| match entry {
            Entry::Card(card) => render_card(index, card, theme, cx),
            Entry::Link(link) => link.view(index, theme, cx),
        })
    }
}

fn text(title: SharedString, theme: &Theme) -> Div {
    let title = div()
        .line_clamp(2)
        .text_ellipsis()
        .text_size(px(14.0))
        .line_height(px(20.0))
        .font_weight(FontWeight::MEDIUM)
        .text_color(theme.text)
        .child(title);
    div()
        .flex_1()
        .min_w_0()
        .flex()
        .flex_col()
        .text_size(px(12.0))
        .line_height(px(LINE))
        .text_color(theme.text_secondary)
        .child(title)
}

fn render_card<T: EventEmitter<PageEvent>>(
    index: usize,
    card: &CardView,
    theme: &Theme,
    cx: &Context<T>,
) -> AnyElement {
    let frame = card_frame(("info-card", index), &card.subject(), Margin::NEAR, theme, cx).flex().gap_3();
    let line = |text: &SharedString| div().truncate().child(text.clone());
    let owner = |name: &Option<SharedString>, id: Option<&SharedString>| {
        name.as_ref().map(|name| channel_name(name, id, false, theme, cx))
    };
    match card {
        CardView::Video(video) => {
            let (title, image) = video.look(cx);
            frame.child(video.thumbnail.view_of(image, PICTURE, PICTURE_HEIGHT, theme)).child(
                text(title, theme)
                    .children(owner(&video.channel, video.channel_id.as_ref()))
                    .children(video.details_line(theme, cx)),
            )
        }
        CardView::Playlist(playlist) => frame.child(playlist.thumbnail.view(PICTURE, PICTURE_HEIGHT, theme, cx)).child(
            text(playlist.title.clone(), theme)
                .children(owner(&playlist.channel, playlist.channel_id.as_ref()))
                .children(playlist.details.as_ref().map(line)),
        ),
        CardView::Short(short) => frame
            .child(short.thumbnail.view_of(short.picture(cx), PICTURE, PICTURE_HEIGHT, theme))
            .child(text(short.label(cx), theme).children(short.visible_details(cx).map(line))),
        CardView::Channel(channel) => {
            let details = channel.visible_details(cx).filter(|_| !hides_counts(cx));
            let picture = channel.picture(cx).cloned().filter(|_| !hides(Part::ChannelPictures, cx));
            frame.child(picture_box(picture, theme)).child(text(channel.label(cx), theme).children(details.map(line)))
        }
        CardView::Game(game) => frame.child(text(game.name.clone(), theme)),
        CardView::Post(post) => frame.child(text(post.author_label(cx), theme)),
    }
    .into_any_element()
}

fn picture_box(picture: Option<ImageSource>, theme: &Theme) -> Div {
    div().flex_none().w(px(PICTURE)).h(px(PICTURE_HEIGHT)).rounded(px(SMALL_RADIUS)).bg(theme.chip).children(
        picture.map(|source| {
            img(source)
                .size_full()
                .aspect_ratio(PICTURE / PICTURE_HEIGHT)
                .rounded(px(SMALL_RADIUS))
                .object_fit(ObjectFit::Cover)
        }),
    )
}

impl LinkCard {
    fn view<T: EventEmitter<PageEvent>>(&self, index: usize, theme: &Theme, cx: &Context<T>) -> AnyElement {
        let place = Place::of(&self.target);
        let is_outside = place.is_none();
        let (opened, asked, hover) = (self.target.clone(), self.target.clone(), theme.chip);
        let picture = self.picture.clone().filter(|_| !hides(Part::Thumbnails, cx));
        let has_line = is_outside || self.subtitle.is_some();
        let line = div()
            .flex()
            .items_center()
            .gap_1()
            .min_w_0()
            .children(self.subtitle.clone().map(|subtitle| div().truncate().child(subtitle)))
            .when(is_outside, |line| line.child(Icon::External.view(14.0, theme.text_secondary)));
        focusable(("info-card", index), theme)
            .m(px(-6.0))
            .p(px(4.0))
            .flex()
            .gap_3()
            .rounded(px(SMALL_RADIUS + 6.0))
            .hover(move |style| style.bg(hover))
            .child(picture_box(picture, theme))
            .child(text(self.title.clone(), theme).when(has_line, |text| text.child(line)))
            .on_click(cx.listener(move |_, _, _, cx| match (&place, &opened) {
                (Some(place), _) => cx.emit(PageEvent::Go(place.clone())),
                (None, Target::Web(url)) => open_in_browser(url, cx),
                (None, _) => {}
            }))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |_, event: &MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                    cx.emit(PageEvent::Menu(link_menu(&asked, event.position)));
                }),
            )
            .into_any_element()
    }
}

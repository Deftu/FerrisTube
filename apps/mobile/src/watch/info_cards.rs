use std::rc::Rc;

use ferristube_innertube::{Card, InfoCard, InfoCards as Found, InfoLink, Teaser as FoundTeaser};
use ferristube_text as text;
use ferristube_ui::theme::Theme;
use gpui::prelude::*;
use gpui::{AnyElement, App, Context, Div, ImageSource, ScrollHandle, SharedString, Stateful, Window, div};

use super::{PanelKind, Watch, WatchEvent};
use crate::destination::Destination;
use crate::shorts_shelf::hider;
use crate::small_row::small_row;
use crate::video::{InPlaylist, Video};

// Channels can add five.
const MOST: usize = 32;

// What the channel recommends while its video plays.
#[derive(Default)]
pub struct InfoCards {
    // Nothing if YouTube shows no button for them on the video.
    title: Option<SharedString>,
    entries: Vec<Entry>,
    teasers: Vec<Teaser>,
    pub scroll: ScrollHandle,
}

struct Entry {
    // What a link says is written like a video, too.
    card: Rc<Video>,
    // Nothing for the card's own video.
    to: Option<Destination>,
}

// Shows for a moment that there is a card. Times are in seconds.
pub struct Teaser {
    pub text: SharedString,
    pub avatar: Option<ImageSource>,
    start: f64,
    end: f64,
}

impl From<Found> for InfoCards {
    fn from(found: Found) -> Self {
        let teaser = |FoundTeaser { text, avatar, start, length }: FoundTeaser| Teaser {
            text: text.into(),
            avatar: avatar.map(Into::into),
            start,
            end: start + length,
        };
        Self {
            title: found.title.map(Into::into),
            entries: found.cards.into_iter().take(MOST).filter_map(Entry::new).collect(),
            teasers: found.teasers.into_iter().map(teaser).collect(),
            scroll: ScrollHandle::new(),
        }
    }
}

impl Entry {
    fn new(card: InfoCard) -> Option<Self> {
        let own = |video: Video| Self { card: Rc::new(video), to: None };
        let link = |title: String, line: Option<String>, picture: Option<String>, to| Self {
            card: Rc::new(Video {
                title: title.into(),
                line: line.unwrap_or_default().into(),
                thumbnail: picture.map(Into::into),
                ..Video::default()
            }),
            to: Some(to),
        };
        let card = match card {
            InfoCard::Card(card) => *card,
            InfoCard::Link(InfoLink { title, subtitle, picture, target }) => {
                return Some(link(title, subtitle, picture, Destination::of(&target)));
            }
        };
        Some(match card {
            Card::Video(video) => own(video.into()),
            Card::Trailer(trailer) => own(trailer.video.into()),
            Card::Playlist(playlist) => {
                let id = playlist.id.clone();
                if playlist.first_video.is_some() {
                    own(Video { playlist: Some(Rc::new(InPlaylist::new(id))), ..playlist.into() })
                } else {
                    Self { card: Rc::new(playlist.into()), to: Some(Destination::Playlist(id)) }
                }
            }
            Card::Short(short) => {
                let to = Destination::Short(short.link.clone());
                Self { card: Rc::new(short.into()), to: Some(to) }
            }
            Card::Channel(channel) => {
                link(channel.name, channel.details, channel.avatar, Destination::channel(channel.id))
            }
            Card::Game(_) | Card::Post(_) => return None,
        })
    }
}

impl InfoCards {
    pub fn title(&self) -> SharedString {
        self.title.clone().unwrap_or_else(|| text::player::CARDS.get().into())
    }

    // The one for this moment of the video.
    pub fn teaser_at(&self, position: f64) -> Option<usize> {
        self.teasers.iter().position(|teaser| (teaser.start..teaser.end).contains(&position))
    }

    pub fn teaser(&self, index: usize) -> Option<&Teaser> {
        self.teasers.get(index)
    }

    pub fn has_teasers(&self) -> bool {
        !self.teasers.is_empty()
    }
}

impl Watch {
    pub fn info_cards(&self) -> &InfoCards {
        &self.info_cards
    }

    // Whether the player gets a button for them.
    pub fn has_info_cards(&self) -> bool {
        self.info_cards.title.is_some() && self.shown_cards().next().is_some()
    }

    pub fn show_info_cards(&mut self, cx: &mut Context<Self>) {
        self.show_panel(PanelKind::Cards, cx);
    }

    // The person can hide some of them, like other videos.
    fn shown_cards(&self) -> impl Iterator<Item = (usize, &Entry)> {
        let hides = hider(Some(&self.sieve));
        let is_shown = move |entry: &Entry| hides.as_ref().is_none_or(|hides| !hides(&entry.card));
        self.info_cards.entries.iter().enumerate().filter(move |(_, entry)| is_shown(entry))
    }

    pub(super) fn info_card_rows(&self, cx: &Context<Self>) -> Vec<Stateful<Div>> {
        let theme = cx.global::<Theme>();
        let row = |(index, entry): (usize, &Entry)| {
            let (opener, to) = (cx.weak_entity(), entry.to.clone());
            let on_open = move |video: &Rc<Video>, _: &mut Window, cx: &mut App| {
                let _ = opener.update(cx, |this, cx| match to.clone() {
                    Some(to) => this.go_to(to, cx),
                    None => {
                        this.close_panel(cx);
                        cx.emit(WatchEvent::Open { video: video.clone(), start: 0.0 });
                    }
                });
            };
            let asker = cx.weak_entity();
            let on_more = entry.to.is_none().then_some(move |video: &Rc<Video>, _: &mut Window, cx: &mut App| {
                let video = video.clone();
                let _ = asker.update(cx, |this, cx| this.offer(&video, cx));
            });
            small_row(index, &entry.card, theme, on_open, on_more, cx)
        };
        self.shown_cards().map(row).collect()
    }

    pub(super) fn render_info_cards(&self, window: &Window, cx: &Context<Self>) -> AnyElement {
        div()
            .id("cards")
            .size_full()
            .overflow_y_scroll()
            .restrict_scroll_to_axis()
            .track_scroll(&self.info_cards.scroll)
            .pb(window.insets().safe_area.bottom)
            .children(self.info_card_rows(cx))
            .into_any_element()
    }
}

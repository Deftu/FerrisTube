use anyhow::{Context, Result, anyhow};
use tokio::join;

use crate::api::YouTube;
use crate::cards::Card;
use crate::feed::{CardSize, Feed, FeedKind, Layout, Message, Section, SectionLink};
use crate::link::PageLink;
use crate::playlist::Playlist;

const SHOWN: usize = 20;

impl YouTube {
    // The website has a page of its own for this, but what it's made of is known from the other pages.
    pub(crate) async fn own_lists(&self) -> Result<Feed> {
        let (history, playlists, watch_later, liked) = join!(
            Box::pin(self.feed(FeedKind::History)),
            Box::pin(self.feed(FeedKind::Playlists)),
            self.playlist("WL", None),
            self.playlist("LL", None),
        );
        let watched = history.map(|feed| cards(feed, |card| matches!(card, Card::Video(_))));
        let playlists = playlists.map(|feed| cards(feed, |card| matches!(card, Card::Playlist(_))));
        let lists = [
            ("History", PageLink::Feed(FeedKind::History), watched),
            ("Playlists", PageLink::Feed(FeedKind::Playlists), playlists),
            ("Watch later", PageLink::Playlist("WL".into()), watch_later.map(videos)),
            ("Liked videos", PageLink::Playlist("LL".into()), liked.map(videos)),
        ];
        let (mut sections, mut failure) = (Vec::new(), None);
        for (title, page, cards) in lists {
            match cards {
                Ok(cards) if cards.is_empty() => {}
                Ok(cards) => sections.push(section(title, page, cards)),
                Err(error) => {
                    log::warn!("{title} is left out: {error:#}");
                    failure = Some(error);
                }
            }
        }
        if sections.is_empty()
            && let Some(error) = failure
        {
            return Err(anyhow!(error)).context("loading your lists");
        }
        let message = Message {
            title: "Nothing here yet".into(),
            text: Some("What you watch, save and like shows up here.".into()),
        };
        Ok(Feed { message: sections.is_empty().then_some(message), sections, ..Feed::default() })
    }
}

fn cards(feed: Feed, is_wanted: fn(&Card) -> bool) -> Vec<Card> {
    feed.sections.into_iter().flat_map(|section| section.cards).filter(is_wanted).take(SHOWN).collect()
}

fn videos(playlist: Playlist) -> Vec<Card> {
    playlist.videos.into_iter().map(|entry| Card::Video(entry.video)).take(SHOWN).collect()
}

fn section(title: &str, page: PageLink, cards: Vec<Card>) -> Section {
    Section {
        title: Some(title.to_owned()),
        subtitle: None,
        more: Some(SectionLink { label: "View all".into(), page }),
        play: None,
        play_videos: None,
        layout: Layout::Shelf,
        size: CardSize::Normal,
        cards,
        removals: Default::default(),
    }
}

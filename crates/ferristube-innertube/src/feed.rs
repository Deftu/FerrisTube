use std::collections::HashMap;
use std::mem::take;

use anyhow::{Context, Result};
use serde_json::{Value, json};
use url::Url;

use crate::api::YouTube;
use crate::cards::{self, Card, FoundVideo, Trailer};
use crate::history::{FeedbackToken, removal_of};
use crate::json::{array, find, text};
use crate::link::{PageLink, is_id};
use crate::playlist;
use crate::rich_text::RichText;
use crate::search::SearchResults;

// What Home, Subscriptions, History, a channel's tab and most other lists are made of.
#[derive(Clone, Debug, Default)]
pub struct Feed {
    pub chips: Vec<Chip>,
    pub sections: Vec<Section>,
    pub next: Option<String>,
    // What YouTube says when there is nothing to list.
    pub message: Option<Message>,
    pub orders: Vec<FeedOrder>,
}

// How a channel's playlists can be sorted.
#[derive(Clone, Debug)]
pub struct FeedOrder {
    pub name: String,
    pub is_selected: bool,
    // For `YouTube::channel`.
    pub params: String,
}

#[derive(Clone, Debug)]
pub struct Chip {
    pub name: String,
    pub token: Option<String>,
    pub is_selected: bool,
}

#[derive(Clone, Debug)]
pub struct Section {
    pub title: Option<String>,
    pub subtitle: Option<String>,
    // "View all"
    pub more: Option<SectionLink>,
    // "Play all"
    pub play: Option<SectionLink>,
    // The same button on a shelf that isn't a playlist.
    pub play_videos: Option<VideoList>,
    pub layout: Layout,
    pub size: CardSize,
    pub cards: Vec<Card>,
    // What takes a video out of the watch history, by the video's ID.
    pub removals: HashMap<String, FeedbackToken>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Layout {
    Grid,
    // One line that scrolls sideways.
    Shelf,
    // A grid with one line until the person asks for the rest.
    Folded,
    List,
}

// How wide a section's cards are, compared to Home's.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CardSize {
    #[default]
    Normal,
    Compact,
    ExtraCompact,
    // As wide on a small window as on a large one.
    Fixed,
    // The same, but closer together and with a line between shelves.
    Dense,
}

#[derive(Clone, Debug)]
pub struct SectionLink {
    pub label: String,
    pub page: PageLink,
}

#[derive(Clone, Debug)]
pub struct VideoList {
    pub label: String,
    // Never empty.
    pub ids: Vec<String>,
}

#[derive(Clone, Debug)]
pub struct Message {
    pub title: String,
    pub text: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FeedKind {
    Home,
    Subscriptions,
    History,
    Playlists,
    // What the person has uploaded.
    YourVideos,
    // The start of each of the person's lists.
    You,
}

impl FeedKind {
    const fn id(self) -> &'static str {
        match self {
            Self::Home => "FEwhat_to_watch",
            Self::Subscriptions => "FEsubscriptions",
            Self::History => "FEhistory",
            Self::Playlists => "FEplaylist_aggregation",
            Self::YourVideos | Self::You => "FElibrary",
        }
    }

    pub(crate) fn of(id: &str) -> Option<Self> {
        let kinds = [Self::Home, Self::Subscriptions, Self::History, Self::Playlists, Self::You];
        kinds.into_iter().find(|kind| kind.id() == id)
    }
}

impl YouTube {
    pub async fn feed(&self, kind: FeedKind) -> Result<Feed> {
        if kind == FeedKind::YourVideos && self.account().is_signed_in() {
            return self.own_uploads().await;
        }
        if kind == FeedKind::You && self.account().is_signed_in() {
            return self.own_lists().await;
        }
        // The list of playlists has no signed-out page, so ask for the one around it.
        let is_refused = kind == FeedKind::Playlists && !self.account().is_signed_in();
        let id = if is_refused { "FElibrary" } else { kind.id() };
        let response = self.web("browse", json!({"browseId": id})).await.context("loading a feed")?;
        Ok(Feed::read(&response["contents"]))
    }

    // `token` comes from `Feed::next` or `Chip::token`.
    pub async fn more_feed(&self, token: &str) -> Result<Feed> {
        let response = self.web("browse", json!({"continuation": token})).await.context("loading more of a feed")?;
        Ok(Feed::read_more(&response))
    }
}

impl Feed {
    // Takes a tab's `content`, or anything around it.
    pub(crate) fn read(content: &Value) -> Self {
        let mut reader = Reader::default();
        reader.read(content, Layout::List);
        reader.finish()
    }

    pub(crate) fn read_more(response: &Value) -> Self {
        let mut reader = Reader::default();
        for action in array(&response["onResponseReceivedActions"]) {
            for name in ["reloadContinuationItemsCommand", "appendContinuationItemsAction"] {
                reader.read(&action[name]["continuationItems"], Layout::Grid);
            }
        }
        reader.finish()
    }
}

#[derive(Default)]
struct Reader {
    feed: Feed,
    // A title that came on its own, for the cards after it.
    heading: Option<String>,
    // For the next section, like the title.
    look: SectionLook,
    // Whether the last section takes the cards that follow.
    is_open: bool,
}

#[derive(Default)]
struct SectionLook {
    subtitle: Option<String>,
    more: Option<SectionLink>,
    play: Option<SectionLink>,
    play_videos: Option<VideoList>,
    size: CardSize,
}

impl Reader {
    fn finish(mut self) -> Feed {
        if !self.feed.sections.is_empty() {
            self.feed.message = None;
        }
        self.feed
    }

    // `layout` is for cards that say nothing about it themselves.
    fn read(&mut self, value: &Value, layout: Layout) {
        match value {
            Value::Array(items) => items.iter().for_each(|item| self.read(item, layout)),
            Value::Object(fields) => fields.iter().for_each(|(name, field)| self.read_field(name, field, layout)),
            _ => {}
        }
    }

    fn read_field(&mut self, name: &str, value: &Value, layout: Layout) {
        match name {
            "contents" | "content" | "richItemRenderer" | "richSectionRenderer" => self.read(value, layout),
            "twoColumnBrowseResultsRenderer" | "singleColumnBrowseResultsRenderer" => {
                let mut tabs =
                    array(&value["tabs"]).iter().flat_map(|tab| tab.as_object()).flat_map(|tab| tab.values());
                if let Some(tab) = tabs.find(|tab| tab["selected"] == true) {
                    self.read(&tab["content"], layout);
                }
            }
            "tabRenderer" | "expandableTabRenderer" => self.read(&value["content"], layout),
            "richGridRenderer" => {
                self.read(&value["header"], Layout::Grid);
                self.read(&value["contents"], Layout::Grid);
            }
            "sectionListRenderer" => {
                self.feed.orders.extend(FeedOrder::read_all(&value["subMenu"]["channelSubMenuRenderer"]));
                self.read(&value["header"], Layout::List);
                self.read(&value["contents"], Layout::List);
            }
            "itemSectionRenderer" => {
                self.start(text(&value["header"]["itemSectionHeaderRenderer"]["title"]));
                self.read(&value["header"], Layout::List);
                self.read(&value["contents"], Layout::List);
                self.is_open = false;
                self.heading = None;
            }
            "shelfRenderer" | "richShelfRenderer" | "reelShelfRenderer" | "gridShelfViewModel" => {
                self.read_shelf(value)
            }
            "horizontalCardListRenderer" => self.read_card_list(value),
            "gridRenderer" => self.read(&value["items"], Layout::Grid),
            "horizontalListRenderer" => self.read(&value["items"], Layout::Shelf),
            "expandedShelfContentsRenderer" | "verticalListRenderer" | "channelFeaturedContentRenderer" => {
                self.read(&value["items"], Layout::List);
            }
            "playlistVideoListRenderer" => self.read(&value["contents"], Layout::List),
            "playlistVideoRenderer" => {
                if let Some(video) = playlist::video(value) {
                    self.add(Card::Video(video), Layout::List);
                }
            }
            "channelVideoPlayerRenderer" => self.read_trailer(value),
            "chipBarViewModel" | "feedFilterChipBarRenderer" | "chipCloudRenderer" => self.read_chips(value),
            "continuationItemRenderer" => {
                self.feed.next = find(value, "token").and_then(text).or(self.feed.next.take());
            }
            "feedNudgeRenderer" => self.set_message(&value["title"], &value["subtitle"]),
            "backgroundPromoRenderer" => self.set_message(&value["title"], &value["bodyText"]),
            "messageRenderer" => {
                self.set_message(&value["text"], &value["subtext"]["messageSubtextRenderer"]["text"]);
            }
            // A list of them never says so when more of it loads.
            "backstagePostThreadRenderer" => {
                if let Some(post) = cards::read(name, value) {
                    self.add(post, Layout::List);
                }
            }
            _ => {
                if let Some(card) = cards::read(name, value) {
                    let removal = removal_of(&card, value);
                    self.add(card, layout);
                    if let Some(section) = self.feed.sections.last_mut() {
                        section.removals.extend(removal);
                    }
                }
            }
        }
    }

    fn read_shelf(&mut self, shelf: &Value) {
        let title = [&shelf["title"], &shelf["header"]["sectionHeaderViewModel"]["headline"]];
        self.start(title.into_iter().find_map(text));
        let has_cards = ["content", "contents", "items"].into_iter().any(|name| !is_empty(&shelf[name]));
        let buttons = array(&shelf["menu"]["menuRenderer"]["topLevelButtons"]);
        self.look = SectionLook {
            subtitle: text(&shelf["subtitle"]),
            more: buttons.iter().find_map(SectionLink::read),
            play: SectionLink::read_play(&shelf["playAllButton"]),
            play_videos: VideoList::read(&shelf["playAllButton"]),
            size: if shelf["content"]["horizontalListRenderer"].is_object() {
                CardSize::Fixed
            } else {
                CardSize::read(&shelf["responsiveContainerConfiguration"]["responsiveSize"])
            },
        };
        let is_folded = shelf["showMoreButton"].is_object() && shelf["isExpanded"] != true;
        self.read(&shelf["content"], Layout::List);
        self.read(&shelf["contents"], if is_folded { Layout::Folded } else { Layout::Shelf });
        self.read(&shelf["items"], Layout::Shelf);
        self.end_shelf(has_cards);
    }

    fn read_card_list(&mut self, shelf: &Value) {
        let header = &shelf["header"]["richListHeaderRenderer"];
        self.start(text(&header["title"]));
        self.look = SectionLook {
            subtitle: text(&header["subtitle"]),
            more: SectionLink::read(&shelf["button"]),
            play: None,
            play_videos: None,
            size: CardSize::Dense,
        };
        self.read(&shelf["cards"], Layout::Shelf);
        self.end_shelf(!is_empty(&shelf["cards"]));
    }

    fn end_shelf(&mut self, has_cards: bool) {
        self.is_open = false;
        self.look = SectionLook::default();
        if has_cards {
            self.heading = None;
        }
    }

    // The video at the top of a channel's page.
    fn read_trailer(&mut self, video: &Value) {
        let Some(video_id) = video["videoId"].as_str() else { return };
        let views = text(&video["viewCountText"]);
        let views_length = views.as_ref().map_or(0, String::len);
        let details: Vec<_> = [views, text(&video["publishedTimeText"])].into_iter().flatten().collect();
        let card = FoundVideo {
            video_id: video_id.to_owned(),
            title: text(&video["title"]).unwrap_or_default(),
            details: (!details.is_empty()).then(|| details.join(" • ")),
            views_length,
            thumbnail: Some(format!("https://i.ytimg.com/vi/{video_id}/hqdefault.jpg")),
            ..FoundVideo::default()
        };
        let about = RichText::read(&video["description"]);
        self.add(Card::Trailer(Box::new(Trailer { video: card, about })), Layout::List);
    }

    fn read_chips(&mut self, bar: &Value) {
        self.feed.chips = Chip::read_all(bar);
    }

    fn set_message(&mut self, title: &Value, about: &Value) {
        let Some(title) = text(title) else { return };
        // Only the words, without the "Learn more" link after them.
        let words = array(&about["runs"]).iter().filter(|run| run["navigationEndpoint"].is_null());
        let words: String = words.filter_map(|run| run["text"].as_str()).collect();
        let about = if words.trim().is_empty() { text(about) } else { Some(words.trim().to_owned()) };
        self.feed.message = Some(Message { title, text: about });
    }

    fn start(&mut self, title: Option<String>) {
        self.is_open = false;
        if title.is_some() {
            self.heading = title;
        }
    }

    fn add(&mut self, card: Card, layout: Layout) {
        let title = self.heading.take();
        match self.feed.sections.last_mut() {
            Some(section) if self.is_open && title.is_none() && section.layout == layout => section.cards.push(card),
            _ => {
                let SectionLook { subtitle, more, play, play_videos, size } = take(&mut self.look);
                let (cards, removals) = (vec![card], HashMap::new());
                self.feed.sections.push(Section {
                    title,
                    subtitle,
                    more,
                    play,
                    play_videos,
                    layout,
                    size,
                    cards,
                    removals,
                });
            }
        }
        self.is_open = true;
    }
}

impl Chip {
    // `bar` is a `chipBarViewModel` or one of the older renderers.
    pub(crate) fn read_all(bar: &Value) -> Vec<Self> {
        let chips = ["chips", "contents"].into_iter().flat_map(|name| array(&bar[name]));
        let chips = chips.filter_map(|chip| {
            let old = &chip["chipCloudChipRenderer"];
            let new = &chip["chipViewModel"];
            Some(Self {
                name: text(&old["text"]).or_else(|| text(&new["text"]))?,
                token: find(&old["navigationEndpoint"], "token")
                    .or_else(|| find(&new["tapCommand"], "token"))
                    .and_then(text),
                is_selected: old["isSelected"] == true || new["selected"] == true,
            })
        });
        chips.collect()
    }
}

impl FeedOrder {
    fn read_all(menu: &Value) -> Vec<Self> {
        let entries = array(&menu["sortSetting"]["sortFilterSubMenuRenderer"]["subMenuItems"]).iter();
        let orders = entries.filter_map(|entry| {
            Some(Self {
                name: text(&entry["title"])?,
                is_selected: entry["selected"] == true,
                params: text(&entry["navigationEndpoint"]["browseEndpoint"]["params"])?,
            })
        });
        orders.collect()
    }
}

impl From<SearchResults> for Feed {
    fn from(results: SearchResults) -> Self {
        let sections = results.sections.into_iter().map(|section| Section {
            title: section.title,
            subtitle: None,
            more: section.more,
            play: None,
            play_videos: None,
            layout: if section.is_grid { Layout::Shelf } else { Layout::List },
            size: CardSize::Normal,
            cards: section.cards,
            removals: HashMap::new(),
        });
        Self { sections: sections.collect(), ..Self::default() }
    }
}

impl SectionLink {
    // From a card at the end of a shelf, such as "View all posts".
    pub(crate) fn read_card(card: &Value) -> Option<Self> {
        let command = &card["rendererContext"]["commandContext"]["onTap"]["innertubeCommand"];
        let page = match (PageLink::read(command)?, text(&command["browseEndpoint"]["params"])) {
            (PageLink::Channel(id), Some(params)) => PageLink::ChannelTab { id, params },
            (page, _) => page,
        };
        Some(Self { label: text(&card["title"])?, page })
    }

    fn read_play(button: &Value) -> Option<Self> {
        let button = &button["buttonRenderer"];
        let video = &button["navigationEndpoint"]["watchEndpoint"];
        let (id, playlist) = (text(&video["videoId"])?, Some(text(&video["playlistId"])?));
        let page = PageLink::Video { id, start: 0.0, playlist, comment: None };
        Some(Self { label: text(&button["text"])?, page })
    }

    fn read(button: &Value) -> Option<Self> {
        let button = &button["buttonRenderer"];
        Some(Self { label: text(&button["text"])?, page: PageLink::read(&button["navigationEndpoint"])? })
    }
}

impl VideoList {
    // Only the button's address names all of them.
    fn read(button: &Value) -> Option<Self> {
        let button = &button["buttonRenderer"];
        let address = button["navigationEndpoint"]["commandMetadata"]["webCommandMetadata"]["url"].as_str()?;
        if !address.starts_with("/watch_videos?") {
            return None;
        }
        let address = Url::parse("https://www.youtube.com").ok()?.join(address).ok()?;
        let (_, ids) = address.query_pairs().find(|(name, _)| name == "video_ids")?;
        let ids: Vec<_> = ids.split(',').filter(|id| is_id(id)).map(str::to_owned).collect();
        (!ids.is_empty()).then_some(Self { label: text(&button["text"])?, ids })
    }
}

impl CardSize {
    fn read(size: &Value) -> Self {
        match size.as_str() {
            Some("RESPONSIVE_SIZE_COMPACT") => Self::Compact,
            Some("RESPONSIVE_SIZE_EXTRA_COMPACT") => Self::ExtraCompact,
            _ => Self::Normal,
        }
    }
}

fn is_empty(value: &Value) -> bool {
    match value {
        Value::Object(fields) => fields.values().all(is_empty),
        Value::Array(items) => items.is_empty(),
        _ => true,
    }
}

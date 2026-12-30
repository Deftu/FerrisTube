use std::time::Duration;

use anyhow::{Context, Result};
use base64::Engine;
use base64::engine::general_purpose::URL_SAFE;
use percent_encoding::{NON_ALPHANUMERIC, percent_decode_str, utf8_percent_encode};
use serde_json::{Value, json};

use crate::api::YouTube;
use crate::bell::ChannelBell;
use crate::cards::join;
use crate::feed::{CardSize, Feed, FeedKind, Layout};
use crate::json::{array, find, image, number, text};
use crate::link::PageLink;
use crate::posts::PostLink;

const MUSIC: &str = "UC-9-kyTW8ZkZNDHQJ6FgpwQ";
const LIVE: &str = "UC4R8DWoMoI7CAwX8_LjQHig";
const GAMING: &str = "UCOpNcN46UbXVtpKMrmU4Abg";
const CHARTS: &str = "FEhype_leaderboard";
const PODCASTS: &str = "FEpodcasts_destination";
const MEMBERSHIPS: &str = "FEchannel_memberships";

const HASHTAG: &str = "FEhashtag";

const SITE: &str = "https://www.youtube.com";
const PICTURE_WIDTH: u64 = 144;
const PROMO_WIDTH: u64 = 1280;
const PROMO_THUMBNAIL_WIDTH: u64 = 196;
const BANNER_WIDTH: u64 = 1707;
const PROMO_TIME: Duration = Duration::from_millis(5500);

// One of the pages under "Explore", or a page of a game.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExplorePage {
    pub id: String,
    pub params: Option<String>,
    // What follows youtube.com/ in its address.
    pub path: String,
    // Only YouTube knows the ID and the params of some addresses.
    pub needs_lookup: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Topic {
    Music,
    Charts,
    Live,
    Gaming,
    Podcasts,
    Memberships,
}

#[derive(Clone, Debug, Default)]
pub struct Explore {
    pub title: Option<String>,
    pub picture: Option<String>,
    // Taller than wide, as a game's box is.
    pub is_box_art: bool,
    pub banner: Option<String>,
    pub details: Option<String>,
    pub channel: Option<ExploreChannel>,
    pub promos: Vec<Promo>,
    // Whether they are above the title, across the whole page.
    pub leads_with_promos: bool,
    pub tabs: Vec<ExploreTab>,
    pub feed: Feed,
}

// What the page's button subscribes to.
#[derive(Clone, Debug)]
pub struct ExploreChannel {
    pub id: String,
    pub is_subscribed: bool,
    pub bell: ChannelBell,
}

#[derive(Clone, Debug)]
pub struct ExploreTab {
    pub name: String,
    pub page: ExplorePage,
    pub is_selected: bool,
}

// A video that the page shows large.
#[derive(Clone, Debug)]
pub struct Promo {
    pub video_id: String,
    pub title: String,
    pub details: Option<String>,
    pub picture: Option<String>,
    pub thumbnail: Option<String>,
    pub channel: Option<String>,
    pub channel_avatar: Option<String>,
    // "LIVE"
    pub badge: Option<String>,
    // "Watch live"
    pub button: Option<String>,
    // Until the next one takes its place.
    pub time: Duration,
}

impl Topic {
    pub(crate) const fn id(self) -> &'static str {
        match self {
            Self::Music => MUSIC,
            Self::Charts => CHARTS,
            Self::Live => LIVE,
            Self::Gaming => GAMING,
            Self::Podcasts => PODCASTS,
            Self::Memberships => MEMBERSHIPS,
        }
    }

    pub(crate) fn of(id: &str) -> Option<Self> {
        [Self::Music, Self::Charts, Self::Live, Self::Gaming, Self::Podcasts, Self::Memberships]
            .into_iter()
            .find(|topic| topic.id() == id)
    }
}

impl ExplorePage {
    pub fn topic(&self) -> Option<Topic> {
        Topic::of(&self.id)
    }

    // Nothing for an ordinary channel.
    pub fn of_channel(id: &str) -> Option<Self> {
        Topic::of(id).map(Self::of_topic)
    }

    pub fn url(&self) -> String {
        format!("{SITE}/{}", self.path)
    }

    // `address` is what follows youtube.com/. A page that YouTube doesn't know by it shows the topic's first one.
    pub(crate) fn at(topic: Topic, address: &str) -> Self {
        Self { id: topic.id().to_owned(), params: None, path: address.to_owned(), needs_lookup: true }
    }

    pub(crate) fn hashtag(tag: &str, is_shorts: bool) -> Self {
        let address = utf8_percent_encode(tag, NON_ALPHANUMERIC);
        Self {
            id: HASHTAG.to_owned(),
            params: Some(hashtag_params(tag, is_shorts)),
            path: format!("hashtag/{address}{}", if is_shorts { "/shorts" } else { "" }),
            needs_lookup: false,
        }
    }

    // "#music"
    pub fn hashtag_name(&self) -> Option<String> {
        let tag = self.path.strip_prefix("hashtag/").filter(|_| self.id == HASHTAG)?.split('/').next()?;
        Some(format!("#{}", percent_decode_str(tag).decode_utf8_lossy()))
    }

    pub(crate) fn of_topic(topic: Topic) -> Self {
        let id = topic.id();
        Self { id: id.to_owned(), params: None, path: format!("channel/{id}"), needs_lookup: false }
    }

    pub(crate) fn read(endpoint: &Value) -> Option<Self> {
        let browse = &endpoint["browseEndpoint"];
        let id = browse["browseId"].as_str()?;
        let addresses = [&endpoint["commandMetadata"]["webCommandMetadata"]["url"], &browse["canonicalBaseUrl"]];
        let path = addresses.into_iter().find_map(Value::as_str).map(|path| path.trim_start_matches('/').to_owned());
        Some(Self {
            id: id.to_owned(),
            params: browse["params"].as_str().map(str::to_owned),
            path: path.unwrap_or_else(|| format!("channel/{id}")),
            needs_lookup: false,
        })
    }
}

// Field 93 of the params has the tag, and which of the page's tabs it is.
fn hashtag_params(tag: &str, is_shorts: bool) -> String {
    const TAB_ALL: u8 = 1;
    const TAB_SHORTS: u8 = 3;
    let mut message = vec![0x0a];
    push_length(&mut message, tag.len());
    message.extend_from_slice(tag.as_bytes());
    message.extend([0x18, if is_shorts { TAB_SHORTS } else { TAB_ALL }]);
    let mut params = vec![0xea, 0x05];
    push_length(&mut params, message.len());
    params.extend(message);
    URL_SAFE.encode(params).replace('=', "%3D")
}

fn push_length(message: &mut Vec<u8>, mut length: usize) {
    while length > 0x7f {
        message.push(0x80 | (length & 0x7f) as u8);
        length >>= 7;
    }
    message.push(length as u8);
}

impl PageLink {
    // Nothing for a page that the app can't show.
    pub(crate) fn read(endpoint: &Value) -> Option<Self> {
        if let Some(post) = PostLink::read(endpoint) {
            return Some(Self::Post(post));
        }
        let page = ExplorePage::read(endpoint)?;
        if page.topic().is_some() {
            return Some(Self::Explore(page));
        }
        if let Some(list) = page.id.strip_prefix("VL") {
            return Some(Self::Playlist(list.to_owned()));
        }
        if page.id.starts_with("UC") {
            return Some(Self::Channel(page.id));
        }
        if page.id == HASHTAG {
            return Some(Self::Explore(page));
        }
        FeedKind::of(&page.id).map(Self::Feed)
    }
}

impl YouTube {
    pub async fn explore(&self, page: &ExplorePage) -> Result<Explore> {
        let found = if page.needs_lookup { self.look_up(page).await? } else { None };
        let page = found.as_ref().unwrap_or(page);
        let mut body = json!({"browseId": page.id});
        if let Some(params) = &page.params {
            body["params"] = json!(params);
        }
        let response = self.web("browse", body).await.context("loading a page to explore")?;
        let mut explore = Explore::read(&response);
        if let Some(name) = page.hashtag_name() {
            if explore.feed.sections.is_empty() && explore.feed.message.is_none() {
                explore.feed = self.search(&name, None).await?.into();
            }
            explore.title.get_or_insert(name);
        }
        Ok(explore)
    }

    async fn look_up(&self, page: &ExplorePage) -> Result<Option<ExplorePage>> {
        let response = self.web("navigation/resolve_url", json!({"url": page.url()})).await;
        let response = response.context("looking for a page to explore")?;
        Ok(ExplorePage::read(&response["endpoint"]))
    }
}

impl Explore {
    fn read(response: &Value) -> Self {
        let mut explore = Self::read_header(&response["header"]);
        let mut content = &Value::Null;
        for tab in array(&response["contents"]["twoColumnBrowseResultsRenderer"]["tabs"]) {
            let tab = &tab["tabRenderer"];
            if tab["selected"] == true {
                content = &tab["content"];
            }
            explore.tabs.extend(ExploreTab::read(tab));
        }
        explore.feed = Feed::read(if content.is_null() { &response["contents"] } else { content });
        for section in explore.feed.sections.iter_mut().filter(|section| section.layout == Layout::Shelf) {
            section.size = CardSize::Dense;
        }
        if explore.promos.is_empty()
            && let Some(carousel) = find(content, "carouselItemRenderer")
        {
            explore.promos = Promo::read_all(carousel);
        }
        explore
    }

    fn read_header(header: &Value) -> Self {
        let page = &header["pageHeaderRenderer"];
        if page.is_object() {
            let view = &page["content"]["pageHeaderViewModel"];
            let picture = [&view["animatedImage"], &view["image"]].into_iter().find_map(|image| find(image, "image"));
            let rows = array(&view["metadata"]["contentMetadataViewModel"]["metadataRows"]);
            let parts = rows.iter().flat_map(|row| array(&row["metadataParts"]));
            let facts: Vec<_> = parts.filter_map(|part| text(&part["text"])).collect();
            return Self {
                title: text(&view["title"]["dynamicTextViewModel"]["text"]).or_else(|| text(&page["pageTitle"])),
                picture: picture.and_then(|picture| image(picture, PICTURE_WIDTH)),
                details: join(&facts),
                ..Self::default()
            };
        }
        let hashtag = &header["hashtagHeaderRenderer"];
        if hashtag.is_object() {
            return Self {
                title: text(&hashtag["hashtag"]),
                details: text(&hashtag["hashtagInfoText"]),
                ..Self::default()
            };
        }
        let game = &header["interactiveTabbedHeaderRenderer"];
        if game.is_object() {
            return Self {
                title: text(&game["title"]),
                picture: image(&game["boxArt"], PICTURE_WIDTH),
                is_box_art: true,
                banner: image(&game["banner"], BANNER_WIDTH),
                details: text(&game["metadata"]),
                ..Self::default()
            };
        }
        let mut explore = Self::default();
        for part in array(&header["carouselHeaderRenderer"]["contents"]) {
            let carousel = &part["carouselItemRenderer"];
            if carousel.is_object() {
                explore.promos = Promo::read_all(carousel);
                explore.leads_with_promos = true;
            }
            let topic = &part["topicChannelDetailsRenderer"];
            if topic.is_object() {
                explore.title = text(&topic["title"]);
                explore.picture = image(&topic["avatar"], PICTURE_WIDTH);
                explore.details = text(&topic["subtitle"]);
                explore.channel = ExploreChannel::read(&topic["subscribeButton"]["subscribeButtonRenderer"]);
            }
        }
        explore
    }
}

impl ExploreChannel {
    fn read(button: &Value) -> Option<Self> {
        Some(Self {
            id: button["channelId"].as_str()?.to_owned(),
            is_subscribed: button["subscribed"] == true,
            bell: ChannelBell::of_button(button),
        })
    }
}

impl ExploreTab {
    fn read(tab: &Value) -> Option<Self> {
        Some(Self {
            name: text(&tab["title"]).filter(|name| !name.is_empty())?,
            page: ExplorePage::read(&tab["endpoint"])?,
            is_selected: tab["selected"] == true,
        })
    }
}

impl Promo {
    fn read_all(carousel: &Value) -> Vec<Self> {
        let thumbnails = array(&carousel["paginationThumbnails"]);
        let promos = array(&carousel["carouselItems"]).iter().enumerate();
        promos
            .filter_map(|(index, item)| Self::read(&item["defaultPromoPanelRenderer"], thumbnails.get(index)))
            .collect()
    }

    fn read(promo: &Value, thumbnail: Option<&Value>) -> Option<Self> {
        let picture = &promo["largeFormFactorBackgroundThumbnail"]["thumbnailLandscapePortraitRenderer"]["landscape"];
        let byline = find(promo, "defaultPromoPanelBylineRenderer").unwrap_or(&Value::Null);
        let badges = array(&byline["badgeRenderers"]);
        Some(Self {
            video_id: promo["navigationEndpoint"]["watchEndpoint"]["videoId"].as_str()?.to_owned(),
            title: text(&promo["title"])?,
            details: text(&promo["description"]).filter(|details| !details.is_empty()),
            picture: image(picture, PROMO_WIDTH),
            thumbnail: image(thumbnail.unwrap_or(picture), PROMO_THUMBNAIL_WIDTH),
            channel: text(&byline["bylineText"]),
            channel_avatar: image(&byline["thumbnailDetails"], 68),
            badge: badges.iter().find_map(|badge| text(&badge["metadataBadgeRenderer"]["label"])),
            button: text(&promo["actionButton"]["buttonRenderer"]["text"]),
            time: number(&promo["minPanelDisplayDurationMs"])
                .filter(|time| (1000.0..60_000.0).contains(time))
                .map_or(PROMO_TIME, |time| Duration::from_secs_f64(time / 1000.0)),
        })
    }
}

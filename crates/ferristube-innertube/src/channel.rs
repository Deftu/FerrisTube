use anyhow::{Context, Result, bail};
use base64::Engine;
use base64::engine::general_purpose::URL_SAFE;
use serde_json::{Value, json};
use url::Url;

use crate::api::YouTube;
use crate::bell::ChannelBell;
use crate::channel_about::ChannelLink;
use crate::feed::{Feed, Message};
use crate::json::{array, find, find_all, image, text};

const BANNER_WIDTH: u64 = 1707;
const AVATAR_WIDTH: u64 = 160;
// Of every channel's search, for when its page wasn't opened before.
const SEARCH: &str = "EgZzZWFyY2jyBgQKAloA";
// A handle can lead to an older address before it leads to the channel.
const MAX_ADDRESSES: usize = 3;
// Before the name of a tab in its params, which is the same in every language.
const NAME_FIELD: u8 = 0x12;

#[derive(Clone, Debug, Default)]
pub struct ChannelPage {
    pub id: String,
    pub name: String,
    pub handle: Option<String>,
    // "25.6M subscribers • 1.2K videos"
    pub details: Option<String>,
    pub description: Option<String>,
    pub link: Option<ChannelLink>,
    // "and 6 more links"
    pub more_links: Option<String>,
    pub community: Option<Community>,
    pub avatar: Option<String>,
    pub banner: Option<String>,
    pub is_verified: bool,
    pub is_subscribed: bool,
    pub bell: ChannelBell,
    // For `YouTube::channel_about`.
    pub about: Option<String>,
    pub tabs: Vec<Tab>,
    // For `YouTube::search_channel`.
    pub search: Option<String>,
    pub feed: Feed,
}

#[derive(Clone, Debug)]
pub struct Community {
    pub label: String,
    pub url: String,
}

#[derive(Clone, Debug)]
pub struct Tab {
    pub name: String,
    pub address: String,
    pub kind: TabKind,
    pub is_selected: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TabKind {
    // For `YouTube::channel`.
    Page(String),
    // One that only the website has.
    Website,
}

impl YouTube {
    // `id` can also be what follows youtube.com/ in a channel's address, like "@name" or "c/name".
    // `tab` comes from `Tab::params`.
    pub async fn channel(&self, id: &str, tab: Option<&str>) -> Result<ChannelPage> {
        let resolved;
        let id = if is_id(id) {
            id
        } else {
            resolved = self.channel_id(id).await?;
            &resolved
        };
        let mut body = json!({"browseId": id});
        if let Some(tab) = tab {
            body["params"] = json!(tab);
        }
        let response = self.web("browse", body).await.context("loading a channel")?;
        Ok(ChannelPage::read(id, &response))
    }

    // `params` comes from `ChannelPage::search`. Only the feed of the answer is about the search.
    pub async fn search_channel(&self, id: &str, params: Option<&str>, query: &str) -> Result<ChannelPage> {
        let resolved;
        let id = if is_id(id) {
            id
        } else {
            resolved = self.channel_id(id).await?;
            &resolved
        };
        let body = json!({"browseId": id, "params": params.unwrap_or(SEARCH), "query": query});
        let response = self.web("browse", body).await.context("searching a channel")?;
        Ok(ChannelPage::read(id, &response))
    }

    async fn channel_id(&self, name: &str) -> Result<String> {
        let mut address = Url::parse("https://www.youtube.com")?;
        if let Ok(mut path) = address.path_segments_mut() {
            path.extend(name.split('/').filter(|part| !part.is_empty()));
        }
        let mut address = String::from(address);
        for _ in 0..MAX_ADDRESSES {
            let response = self.web("navigation/resolve_url", json!({"url": address})).await;
            let response = response.context("looking for a channel")?;
            let endpoint = &response["endpoint"];
            if let Some(id) = endpoint["browseEndpoint"]["browseId"].as_str().filter(|id| is_id(id)) {
                return Ok(id.to_owned());
            }
            let Some(next) = endpoint["urlEndpoint"]["url"].as_str() else { break };
            address = next.to_owned();
        }
        bail!("there is no channel at this address")
    }
}

impl ChannelPage {
    fn read(id: &str, response: &Value) -> Self {
        let header = &response["header"];
        let mut page = if header["pageHeaderRenderer"].is_object() {
            Self::from_header(&header["pageHeaderRenderer"], response)
        } else {
            Self::from_old_header(&header["c4TabbedHeaderRenderer"])
        };
        page.id = id.to_owned();

        let metadata = &response["metadata"]["channelMetadataRenderer"];
        if page.name.is_empty() {
            page.name = text(&metadata["title"]).unwrap_or_default();
        }
        page.avatar = page.avatar.or_else(|| image(&metadata["avatar"], AVATAR_WIDTH));
        // The header has only the beginning.
        let description = text(&metadata["description"]).or(page.description);
        page.description =
            description.map(|description| description.trim().to_owned()).filter(|description| !description.is_empty());

        let mut content = &Value::Null;
        for tab in array(&response["contents"]["twoColumnBrowseResultsRenderer"]["tabs"]) {
            let shown = &tab["tabRenderer"];
            let is_selected = [shown, &tab["expandableTabRenderer"]].into_iter().any(|tab| tab["selected"] == true);
            if is_selected {
                content = if shown.is_object() { &shown["content"] } else { &tab["expandableTabRenderer"]["content"] };
            }
            page.tabs.extend(Tab::read(shown));
            let search = &tab["expandableTabRenderer"]["endpoint"]["browseEndpoint"]["params"];
            page.search = page.search.or_else(|| search.as_str().map(str::to_owned));
        }
        page.feed = Feed::read(content);

        // This is all YouTube sends for a channel that is gone.
        let alert = array(&response["alerts"]).iter().find_map(|alert| text(&alert["alertRenderer"]["text"]));
        if content.is_null() {
            page.feed.message = alert.map(|title| Message { title, text: None }).or(page.feed.message);
        }
        page
    }

    fn from_header(header: &Value, response: &Value) -> Self {
        let view = &header["content"]["pageHeaderViewModel"];
        let title = &view["title"]["dynamicTextViewModel"]["text"];

        let rows = array(&view["metadata"]["contentMetadataViewModel"]["metadataRows"]);
        let parts = rows.iter().flat_map(|row| array(&row["metadataParts"])).filter_map(|part| text(&part["text"]));
        let (handles, details): (Vec<_>, Vec<_>) = parts.partition(|part| part.starts_with('@'));

        let links = &view["attribution"]["attributionViewModel"];

        Self {
            name: text(title).or_else(|| text(&header["pageTitle"])).unwrap_or_default().trim().to_owned(),
            handle: handles.into_iter().next(),
            details: join(&details),
            description: text(&view["description"]["descriptionPreviewViewModel"]["description"]),
            link: ChannelLink::read(&links["text"]),
            more_links: text(&links["suffix"]).filter(|text| !text.is_empty()),
            community: Community::read(&view["actions"]),
            avatar: find(&view["image"], "avatarViewModel").and_then(|avatar| image(&avatar["image"], AVATAR_WIDTH)),
            banner: image(&view["banner"]["imageBannerViewModel"]["image"], BANNER_WIDTH),
            is_verified: is_verified(title),
            is_subscribed: is_subscribed(&view["actions"], response),
            bell: bell(&view["actions"], response),
            about: find(view, "engagementPanelSectionListRenderer")
                .and_then(|panel| find(panel, "token")?.as_str())
                .map(str::to_owned),
            ..Self::default()
        }
    }

    fn from_old_header(header: &Value) -> Self {
        let details: Vec<_> =
            [&header["subscriberCountText"], &header["videosCountText"]].into_iter().filter_map(text).collect();
        Self {
            name: text(&header["title"]).unwrap_or_default(),
            handle: text(&header["channelHandleText"]),
            details: join(&details),
            description: text(&header["tagline"]["channelTaglineRenderer"]["content"]),
            avatar: image(&header["avatar"], AVATAR_WIDTH),
            banner: image(&header["banner"], BANNER_WIDTH),
            is_verified: array(&header["badges"]).iter().any(|badge| {
                let style = badge["metadataBadgeRenderer"]["style"].as_str().unwrap_or_default();
                style.contains("VERIFIED")
            }),
            is_subscribed: header["subscribeButton"]["subscribeButtonRenderer"]["subscribed"] == true,
            bell: ChannelBell::of_button(&header["subscribeButton"]["subscribeButtonRenderer"]),
            ..Self::default()
        }
    }
}

impl Community {
    fn read(actions: &Value) -> Option<Self> {
        let mut buttons = Vec::new();
        find_all(actions, "buttonViewModel", &mut buttons);
        let button = buttons.into_iter().find(|button| button["iconName"] == "PEOPLE_GROUP")?;
        let url = find(&button["onTap"], "webCommandMetadata")?["url"].as_str()?;
        Some(Self {
            label: text(&button["title"])?,
            url: Url::parse("https://www.youtube.com").ok()?.join(url).ok()?.into(),
        })
    }
}

impl Tab {
    // Leaves out what is in the header anyway.
    fn read(tab: &Value) -> Option<Self> {
        let url = tab["endpoint"]["commandMetadata"]["webCommandMetadata"]["url"].as_str().unwrap_or_default();
        let kind = match url.rsplit('/').next() {
            Some("about") => return None,
            Some("store") => TabKind::Website,
            _ => TabKind::Page(tab["endpoint"]["browseEndpoint"]["params"].as_str()?.to_owned()),
        };
        let address = Url::parse("https://www.youtube.com").ok()?.join(url).ok()?.into();
        Some(Self { name: text(&tab["title"])?, address, kind, is_selected: tab["selected"] == true })
    }
}

// The button names an entity, and the entity says whether it's on.
pub fn is_verified(title: &Value) -> bool {
    let mut icons = Vec::new();
    find_all(&title["attachmentRuns"], "imageName", &mut icons);
    icons.iter().any(|icon| *icon == "CHECK_CIRCLE_FILLED" || *icon == "AUDIO_BADGE")
}

pub fn is_subscribed(actions: &Value, response: &Value) -> bool {
    let Some(button) = find(actions, "subscribeButtonViewModel") else {
        return find(actions, "subscribeButtonRenderer").is_some_and(|button| button["subscribed"] == true);
    };
    let state = &button["subscribeButtonContent"]["subscribeState"];
    let keys = [&button["stateEntityStoreKey"], &state["key"]];
    let updates = array(&response["frameworkUpdates"]["entityBatchUpdate"]["mutations"]);
    let entity = updates.iter().find_map(|update| {
        let is_named = keys.iter().any(|key| key.is_string() && **key == update["entityKey"]);
        update["payload"]["subscriptionStateEntity"]["subscribed"].as_bool().filter(|_| is_named)
    });
    entity.unwrap_or(state["subscribed"] == true)
}

pub fn bell(actions: &Value, response: &Value) -> ChannelBell {
    match find(actions, "subscribeButtonViewModel") {
        Some(button) => ChannelBell::of_view_model(button, response),
        None => find(actions, "subscribeButtonRenderer").map(ChannelBell::of_button).unwrap_or_default(),
    }
}

// The rest of the params says how the tab is sorted, and other things that don't matter here.
pub fn is_same_tab(one: &str, other: &str) -> bool {
    let name = |params: &str| {
        let message = URL_SAFE.decode(params.replace("%3D", "=")).ok()?;
        let (&[NAME_FIELD, length], rest) = message.split_first_chunk()? else { return None };
        rest.get(..usize::from(length)).map(<[u8]>::to_vec)
    };
    one == other || name(one).is_some_and(|one| Some(one) == name(other))
}

fn is_id(text: &str) -> bool {
    text.len() == 24 && text.starts_with("UC")
}

fn join(parts: &[String]) -> Option<String> {
    (!parts.is_empty()).then(|| parts.join(" • "))
}

use std::collections::HashSet;

use anyhow::{Context, Result, ensure};
use base64::Engine;
use base64::engine::general_purpose::URL_SAFE;
use serde_json::{Value, json};

use crate::api::YouTube;
use crate::dismissal::Dismissal;
use crate::json::{array, find, image, text};
use crate::link::is_id;
use crate::menu::menu_items;
use crate::rich_text::{RichText, Target, target};
use crate::watch::{Channel, LikeStatus};

const AVATAR_WIDTH: u64 = 88;
const THUMBNAIL_WIDTH: u64 = 405;
const MAX_TOKEN: usize = 16 * 1024;
const MAX_TEXT: usize = 32 * 1024;
const MAX_LABEL: usize = 300;
const MAX_LABELS: usize = 8;
const MAX_FACTS: usize = 6;
const MAX_BATCH: usize = 50;
const MAX_ENTRIES: usize = 5000;
// YouTube can keep sending a next page without anything new on it.
const MAX_EMPTY_BATCHES: u8 = 3;

// What the guide's Shorts entry asks with, the same for everyone.
const SEEDLESS_PARAMS: &str = "CA8%3D";
const DEFAULT_PARAMS: &str = "CAUwAg%3D%3D";

// What opens a Short. The website sends all of it back to get the Short and the ones after it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ShortLink {
    pub video_id: String,
    pub params: Option<String>,
    pub player_params: Option<String>,
    // Says which list it was opened from.
    pub sequence_params: Option<String>,
    // The first picture, in the Short's own shape.
    pub thumbnail: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum ShortEntry {
    Short(ShortLink),
    // The app can't show these two, so skip them.
    Ad,
    Other,
}

#[derive(Clone, Debug, Default)]
pub struct ShortsBatch {
    pub entries: Vec<ShortEntry>,
    pub next: Option<String>,
}

// The Shorts to go through, without repeats.
#[derive(Clone, Debug)]
pub struct ShortsOrder {
    entries: Vec<ShortEntry>,
    seen: HashSet<String>,
    next: Option<String>,
    empty_batches: u8,
}

#[derive(Clone, Debug, Default)]
pub struct Short {
    pub title: RichText,
    pub channel: Channel,
    // Reads like "@name".
    pub handle: Option<String>,
    // Reads like "179K", or "Like" when there is no count.
    pub likes: Option<String>,
    pub likes_when_liked: Option<String>,
    pub like_status: LikeStatus,
    pub comment_count: Option<String>,
    // Pass it to `YouTube::comments`. Nothing when comments are turned off.
    pub comments: Option<String>,
    pub sound: Option<ShortSound>,
    pub labels: Vec<ShortLabel>,
    // Reads like "4,693,620 views".
    pub views: Option<String>,
    // Reads like "2 years ago".
    pub date: Option<String>,
    // Reads like "Sep 5, 2024".
    pub exact_date: Option<String>,
    // The big numbers above the description.
    pub facts: Vec<ShortFact>,
    pub description: RichText,
    // Only for whoever is signed in.
    pub dismissals: Vec<Dismissal>,
    // Reads like "Report". Only the website can do it.
    pub report: Option<String>,
}

#[derive(Clone, Debug)]
pub struct ShortSound {
    // Reads like "Original Sound".
    pub title: String,
    pub picture: Option<String>,
    // What the list of Shorts with this sound has at its top.
    pub name: Option<String>,
    pub owner: Option<String>,
    // Pass it to `YouTube::more_feed` for the Shorts with this sound.
    pub shorts: Option<String>,
}

// A line near the title, such as a related video or a search.
#[derive(Clone, Debug)]
pub struct ShortLabel {
    pub text: String,
    pub target: Option<Target>,
}

// Reads like "4.6M" and "Views".
#[derive(Clone, Debug)]
pub struct ShortFact {
    pub value: String,
    pub label: String,
    // Not the date.
    pub is_count: bool,
}

impl YouTube {
    pub async fn short(&self, link: &ShortLink) -> Result<Short> {
        let mut player = json!({"videoId": link.video_id});
        if let Some(params) = &link.player_params {
            player["params"] = json!(params);
        }
        let body = json!({
            "playerRequest": player,
            "params": link.params.as_deref().unwrap_or(DEFAULT_PARAMS),
            "disablePlayerResponse": true,
        });
        let response = self.web("reel/reel_item_watch", body).await.context("loading a Short")?;
        Short::read(&response, &link.video_id)
    }

    // The Short that YouTube picks when nothing says where to start.
    pub async fn first_short(&self) -> Result<(ShortLink, Short)> {
        let body = json!({
            "params": SEEDLESS_PARAMS,
            "inputType": "REEL_WATCH_INPUT_TYPE_SEEDLESS",
            "disablePlayerResponse": true,
        });
        let response = self.web("reel/reel_item_watch", body).await.context("loading Shorts")?;
        let link = read_first(&response).context("YouTube sent no Short to start with")?;
        let short = Short::read(&response, &link.video_id)?;
        Ok((link, short))
    }

    // `token` comes from `ShortsOrder::next`.
    pub async fn more_shorts(&self, token: &str) -> Result<ShortsBatch> {
        let body = json!({"sequenceParams": token});
        let response = self.web("reel/reel_watch_sequence", body).await.context("loading more Shorts")?;
        Ok(ShortsBatch::read(&response))
    }
}

impl ShortLink {
    // For a link, where nothing else is known.
    pub fn from_id(video_id: impl Into<String>) -> Self {
        Self { video_id: video_id.into(), ..Self::default() }
    }

    // Takes a `reelWatchEndpoint`.
    pub(crate) fn read(endpoint: &Value) -> Option<Self> {
        let video_id = endpoint["videoId"].as_str().filter(|id| is_id(id))?;
        Some(Self {
            video_id: video_id.to_owned(),
            params: token(&endpoint["params"]),
            player_params: token(&endpoint["playerParams"]),
            sequence_params: token(&endpoint["sequenceParams"]),
            thumbnail: image(&endpoint["thumbnail"], THUMBNAIL_WIDTH).filter(|url| url.len() <= MAX_LABEL),
        })
    }

    fn sequence(&self) -> Option<String> {
        self.sequence_params
            .clone()
            .or_else(|| is_id(&self.video_id).then(|| encode(&[b"\n\x0b", self.video_id.as_bytes()].concat())))
    }
}

impl ShortEntry {
    fn read(entry: &Value) -> Self {
        let endpoint = &entry["command"]["reelWatchEndpoint"];
        if endpoint["adClientParams"]["isAd"] == true {
            return Self::Ad;
        }
        ShortLink::read(endpoint).map_or(Self::Other, Self::Short)
    }
}

impl ShortsBatch {
    fn read(response: &Value) -> Self {
        Self {
            entries: array(&response["entries"]).iter().take(MAX_BATCH).map(ShortEntry::read).collect(),
            next: token(&response["continuationEndpoint"]["continuationCommand"]["token"]),
        }
    }
}

impl ShortsOrder {
    pub fn new(first: ShortLink) -> Self {
        Self {
            seen: HashSet::from([first.video_id.clone()]),
            next: first.sequence(),
            entries: vec![ShortEntry::Short(first)],
            empty_batches: 0,
        }
    }

    pub fn entries(&self) -> &[ShortEntry] {
        &self.entries
    }

    // Pass it to `YouTube::more_shorts`. Nothing at the end.
    pub fn next(&self) -> Option<&str> {
        self.next.as_deref()
    }

    pub fn short(&self, index: usize) -> Option<&ShortLink> {
        match self.entries.get(index)? {
            ShortEntry::Short(link) => Some(link),
            ShortEntry::Ad | ShortEntry::Other => None,
        }
    }

    pub fn short_after(&self, index: usize) -> Option<usize> {
        (index.saturating_add(1)..self.entries.len()).find(|&index| self.short(index).is_some())
    }

    pub fn short_before(&self, index: usize) -> Option<usize> {
        (0..index.min(self.entries.len())).rev().find(|&index| self.short(index).is_some())
    }

    // Leaves it out from now on.
    pub fn skip(&mut self, index: usize) {
        if let Some(entry) = self.entries.get_mut(index) {
            *entry = ShortEntry::Other;
        }
    }

    pub fn add(&mut self, batch: ShortsBatch) {
        let mut has_new = false;
        for entry in batch.entries {
            if self.entries.len() >= MAX_ENTRIES {
                break;
            }
            if let ShortEntry::Short(link) = &entry {
                if !self.seen.insert(link.video_id.clone()) {
                    continue;
                }
                has_new = true;
            }
            self.entries.push(entry);
        }
        self.empty_batches = if has_new { 0 } else { self.empty_batches.saturating_add(1) };
        let is_over = self.entries.len() >= MAX_ENTRIES || self.empty_batches >= MAX_EMPTY_BATCHES;
        self.next = batch.next.filter(|next| !is_over && self.next.as_ref() != Some(next));
    }
}

impl Short {
    fn read(response: &Value, video_id: &str) -> Result<Self> {
        let overlay = &response["overlay"]["reelPlayerOverlayRenderer"];
        let is_refused = response["status"].as_str().is_some_and(|status| !status.ends_with("_SUCCEEDED"));
        ensure!(overlay.is_object() && !is_refused, "This Short is unavailable");

        let view = &overlay["playerOverlay"]["reelPlayerOverlayViewModel"];
        let lines = array(&view["metapanel"]["reelMetapanelViewModel"]["metadataItems"]);
        let line = |name: &str| lines.iter().map(|line| &line[name]).find(|line| line.is_object());
        let bar = line("reelChannelBarViewModel").unwrap_or(&Value::Null);
        let buttons = array(&view["actionBar"]["reelActionBarViewModel"]["buttonViewModels"]);
        let button = |name: &str| buttons.iter().map(|button| &button[name]).find(|button| button.is_object());
        let likes = button("likeButtonViewModel").unwrap_or(&Value::Null);
        let likes_on = |side: &str| label(&find(likes, side)?["buttonViewModel"]["title"]);
        let comments = buttons
            .iter()
            .map(|button| &button["buttonViewModel"])
            .find(|button| button["iconName"] == "SHORTS_COMMENT")
            .filter(|button| button["state"] != "BUTTON_VIEW_MODEL_STATE_DISABLED");

        let about = panel(response, "engagement-panel-structured-description");
        let header = find(about, "videoDescriptionHeaderRenderer").unwrap_or(&Value::Null);
        let body = find(about, "expandableVideoDescriptionBodyRenderer").unwrap_or(&Value::Null);
        let title = line("shortsVideoTitleViewModel").map_or(&header["title"], |line| &line["text"]);

        Ok(Self {
            title: rich(title),
            channel: read_channel(bar, header, response),
            handle: label(&bar["channelName"]),
            likes: likes_on("defaultButtonViewModel"),
            likes_when_liked: likes_on("toggledButtonViewModel"),
            like_status: match find(likes, "likeStatus").and_then(Value::as_str) {
                Some("LIKE") => LikeStatus::Liked,
                Some("DISLIKE") => LikeStatus::Disliked,
                _ => LikeStatus::None,
            },
            comment_count: comments.and_then(|button| label(&button["title"])),
            comments: comments
                .and(find(panel(response, "engagement-panel-comments-section"), "token"))
                .and_then(|_| comments_token(video_id)),
            sound: button("pivotButtonViewModel").and_then(|pivot| ShortSound::read(pivot, response)),
            labels: labels(lines),
            views: label(&header["views"]),
            date: label(&overlay["reelPlayerHeaderSupportedRenderers"]["reelPlayerHeaderRenderer"]["timestampText"]),
            exact_date: label(&header["publishDate"]),
            facts: array(&header["factoid"])
                .iter()
                .filter_map(|fact| ShortFact::read(fact, &header["publishDate"]))
                .take(MAX_FACTS)
                .collect(),
            description: rich(match &body["attributedDescriptionBodyText"] {
                Value::Null => &body["descriptionBodyText"],
                attributed => attributed,
            }),
            dismissals: Dismissal::read_all(&overlay["menu"]),
            report: menu_items(&overlay["menu"]).into_iter().find(|item| item.icon == "FLAG").map(|item| item.label),
        })
    }
}

impl ShortSound {
    fn read(pivot: &Value, response: &Value) -> Option<Self> {
        let list = panel(response, "engagement-panel-shorts-audio-pivot");
        let header = find(list, "pageHeaderViewModel").unwrap_or(&Value::Null);
        Some(Self {
            title: label(&pivot["soundAttributionTitle"])?,
            picture: image(&pivot["thumbnail"], AVATAR_WIDTH),
            name: label(&header["title"]["dynamicTextViewModel"]["text"]),
            owner: find(&header["metadata"], "avatarStackViewModel").and_then(|owner| label(&owner["text"])),
            shorts: find(&list["content"], "continuationCommand").and_then(|command| token(&command["token"])),
        })
    }
}

impl ShortLabel {
    fn read(line: &Value) -> Option<Self> {
        let text = ["text", "titleFormatted", "title"].iter().find_map(|name| label(find(line, name)?))?;
        let command = find(line, "innertubeCommand").unwrap_or(&Value::Null);
        let search = label(&command["searchEndpoint"]["query"]).map(Target::Search);
        Some(Self { target: search.or_else(|| target(command, &text)), text })
    }
}

impl ShortFact {
    fn read(fact: &Value, date: &Value) -> Option<Self> {
        let is_age = fact["uploadTimeFactoidRenderer"].is_object();
        let fact = find(fact, "factoidRenderer")?;
        let is_date = is_age || text(date).is_some_and(|date| fact["accessibilityText"] == date);
        Some(Self { value: label(&fact["value"])?, label: label(&fact["label"])?, is_count: !is_date })
    }
}

fn read_first(response: &Value) -> Option<ShortLink> {
    let link = ShortLink::read(&response["replacementEndpoint"]["reelWatchEndpoint"])?;
    Some(ShortLink { sequence_params: token(&response["sequenceContinuation"]).or(link.sequence_params), ..link })
}

fn read_channel(bar: &Value, header: &Value, response: &Value) -> Channel {
    let links = [&bar["channelName"], &bar["decoratedAvatarViewModel"], &header["channelNavigationEndpoint"]];
    let id = links.into_iter().filter_map(|link| find(link, "browseId")?.as_str()).find(|id| id.starts_with("UC"));
    let key = &bar["subscribeStateEntityStoreKey"];
    let updates = array(&response["frameworkUpdates"]["entityBatchUpdate"]["mutations"]);
    let state = updates.iter().find(|update| key.is_string() && update["entityKey"] == *key);
    let avatar = find(&bar["decoratedAvatarViewModel"], "avatarViewModel").and_then(|it| image(&it["image"], 48));
    Channel {
        id: id.unwrap_or_default().to_owned(),
        name: label(&header["channel"]).or_else(|| label(&bar["channelName"])).unwrap_or_default(),
        avatar: image(&header["channelThumbnail"], AVATAR_WIDTH).or(avatar),
        is_subscribed: state.is_some_and(|state| state["payload"]["subscriptionStateEntity"]["subscribed"] == true),
        ..Channel::default()
    }
}

fn labels(lines: &[Value]) -> Vec<ShortLabel> {
    lines
        .iter()
        .filter_map(Value::as_object)
        .flatten()
        .filter(|(name, _)| !matches!(name.as_str(), "reelChannelBarViewModel" | "shortsVideoTitleViewModel"))
        .flat_map(|(name, line)| match name.as_str() {
            "reelCarouselViewModel" => array(&line["buttonViewModels"]),
            _ => std::slice::from_ref(line),
        })
        .filter_map(ShortLabel::read)
        .take(MAX_LABELS)
        .collect()
}

fn panel<'a>(response: &'a Value, id: &str) -> &'a Value {
    let mut panels = array(&response["engagementPanels"]).iter();
    panels
        .find_map(|panel| {
            let panel = &panel["engagementPanelSectionListRenderer"];
            (panel["targetId"] == id).then_some(panel)
        })
        .unwrap_or(&Value::Null)
}

// The token in the Short's own panel only works with another endpoint, which sends comments in another
// shape. This one is what the page of a normal video has.
fn comments_token(video_id: &str) -> Option<String> {
    let id = video_id.as_bytes();
    let parts = [b"\x12\r\x12\x0b", id, b"\x18\x062%\"\x11\"\x0b", id, b"0\0x\x02B\x10comments-section"];
    is_id(video_id).then(|| encode(&parts.concat()))
}

// The way YouTube's tokens are written, ready for an address.
fn encode(bytes: &[u8]) -> String {
    URL_SAFE.encode(bytes).replace('=', "%3D")
}

fn token(value: &Value) -> Option<String> {
    value.as_str().filter(|token| !token.is_empty() && token.len() <= MAX_TOKEN).map(str::to_owned)
}

fn label(value: &Value) -> Option<String> {
    text(value).filter(|text| !text.trim().is_empty() && text.len() <= MAX_LABEL)
}

fn rich(value: &Value) -> RichText {
    let rich = RichText::read(value);
    if rich.text.len() <= MAX_TEXT { rich } else { RichText::default() }
}

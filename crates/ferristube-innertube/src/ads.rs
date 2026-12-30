// Adapted from Aeri (GPL-3.0-only). See THIRD-PARTY.md.

use std::sync::Arc;

use serde_json::Value;
use url::form_urlencoded;

use crate::config::Config;
use crate::json::{array, find, number, text};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AdEvent {
    Impression,
    Start,
    FirstQuartile,
    Midpoint,
    ThirdQuartile,
    Complete,
    Skip,
    Pause,
    Resume,
    Mute,
    Unmute,
    Click,
    Error,
}

const MOST_REASONS: usize = 12;
const LONGEST_REASON: usize = 1000;

// Why YouTube shows an ad to this person, in its words.
#[derive(Clone, Debug)]
pub struct AdReasons {
    pub title: Option<String>,
    pub lines: Vec<String>,
    pub message: Option<String>,
}

#[derive(Clone, Debug)]
pub struct Ad {
    pub video_id: Option<String>,
    pub duration: Option<f64>,
    pub skip_after: Option<f64>,
    pub title: Option<String>,
    pub site: Option<String>,
    pub button: Option<String>,
    pub click_url: Option<String>,
    pub reasons: Option<AdReasons>,
    pub(crate) user_agent: &'static str,
    // Who asked for the video that the ad belongs to.
    pub(crate) config: Arc<Config>,
    pings: Value,
}

impl AdReasons {
    fn read(overlay: &Value) -> Option<Self> {
        let dialog = find(find(overlay, "adInfoRenderer")?, "adInfoDialogRenderer")?;
        let some = |value: &Value| text(value).filter(|text| !text.trim().is_empty() && text.len() <= LONGEST_REASON);
        let lines = array(&dialog["adReasons"]).iter().filter_map(some).take(MOST_REASONS).collect::<Vec<_>>();
        let message = some(&dialog["dialogMessage"]);
        let is_empty = lines.is_empty() && message.is_none();
        (!is_empty).then(|| Self { title: some(&dialog["title"]), lines, message })
    }
}

impl Ad {
    pub(crate) fn read(renderer: &Value, user_agent: &'static str, config: &Arc<Config>) -> Self {
        let variables = renderer["playerVars"].as_str().unwrap_or_default();
        let variable = |wanted: &str| {
            let mut pairs = form_urlencoded::parse(variables.as_bytes());
            pairs.find(|(name, _)| name == wanted).map(|(_, value)| value.into_owned())
        };
        let overlay = &renderer["playerOverlay"];
        let label = |key: &str| find(overlay, key).and_then(text).filter(|label| !label.is_empty());
        let video_id = renderer["externalVideoId"].as_str().map(str::to_owned).or_else(|| variable("video_id"));
        Self {
            video_id: video_id.filter(|id| !id.is_empty()),
            duration: variable("length_seconds").and_then(|seconds| seconds.parse().ok()).filter(|&s: &f64| s > 0.0),
            skip_after: number(&renderer["skipOffsetMilliseconds"]).map(|offset| offset / 1000.0),
            title: label("headline").or_else(|| label("title")),
            site: label("visitAdvertiserText").or_else(|| label("description")),
            button: find(overlay, "actionButton").and_then(|button| find(button, "text")).and_then(text),
            click_url: renderer["clickthroughEndpoint"]["urlEndpoint"]["url"].as_str().map(str::to_owned),
            reasons: AdReasons::read(overlay),
            user_agent,
            config: config.clone(),
            pings: renderer["pings"].clone(),
        }
    }

    // YouTube holds the video back until its ads could have been skipped or have finished.
    pub fn shortest_time(&self) -> f64 {
        self.skip_after.or(self.duration).unwrap_or(0.0)
    }

    pub(crate) fn urls(&self, event: AdEvent) -> impl Iterator<Item = &str> {
        let key = match event {
            AdEvent::Impression => "impressionPings",
            AdEvent::Start => "startPings",
            AdEvent::FirstQuartile => "firstQuartilePings",
            AdEvent::Midpoint => "secondQuartilePings",
            AdEvent::ThirdQuartile => "thirdQuartilePings",
            AdEvent::Complete => "completePings",
            AdEvent::Skip => "skipPings",
            AdEvent::Pause => "pausePings",
            AdEvent::Resume => "resumePings",
            AdEvent::Mute => "mutePings",
            AdEvent::Unmute => "unmutePings",
            AdEvent::Click => "clickthroughPings",
            AdEvent::Error => "errorPings",
        };
        array(&self.pings[key]).iter().filter_map(|ping| ping["baseUrl"].as_str())
    }
}

pub(crate) fn before_video(response: &Value, user_agent: &'static str, config: &Arc<Config>) -> Vec<Ad> {
    let mut renderers = Vec::new();
    for placement in array(&response["adPlacements"]) {
        let placement = &placement["adPlacementRenderer"];
        if placement["config"]["adPlacementConfig"]["kind"] == "AD_PLACEMENT_KIND_START" {
            renderers.push(&placement["renderer"]);
        }
    }
    for slot in array(&response["adSlots"]) {
        let slot = &slot["adSlotRenderer"];
        if slot["adSlotMetadata"]["triggerEvent"] != "SLOT_TRIGGER_EVENT_BEFORE_CONTENT" {
            continue;
        }
        let content = &slot["fulfillmentContent"]["fulfilledLayout"]["playerBytesAdLayoutRenderer"]["renderingContent"];
        renderers.push(content);
        for layout in array(&content["playerBytesSequentialLayoutRenderer"]["sequentialLayouts"]) {
            renderers.push(&layout["playerBytesAdLayoutRenderer"]["renderingContent"]);
        }
    }
    renderers
        .into_iter()
        .map(|renderer| &renderer["instreamVideoAdRenderer"])
        .filter(|renderer| renderer.is_object())
        .map(|renderer| Ad::read(renderer, user_agent, config))
        .collect()
}

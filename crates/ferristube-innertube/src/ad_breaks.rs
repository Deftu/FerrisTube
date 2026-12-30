use std::collections::BTreeMap;
use std::sync::Arc;

use anyhow::{Context, Result};
use serde_json::{Value, json};
use url::Url;

use crate::ads::Ad;
use crate::api::YouTube;
use crate::config::Config;
use crate::json::{array, number};
use crate::own_host::own_address;
use crate::player::Player;

const MAX_BREAKS: usize = 200;
const MAX_ADS: usize = 20;

// Ads during the video or after it. The ones before it are in `Player::ads`.
#[derive(Clone, Debug)]
pub struct PlannedBreak {
    pub place: BreakPlace,
    // Empty if they have to be asked for.
    pub ads: Vec<Ad>,
    pub request: Option<BreakRequest>,
    // Whether the progress bar shows where it is.
    pub is_marked: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum BreakPlace {
    // Due as soon as the video is anywhere between these, also after seeking there.
    During { start: f64, end: f64 },
    AfterVideo,
}

// Pass it to `YouTube::ad_break` when the break is due.
#[derive(Clone, Debug)]
pub struct BreakRequest {
    // How many seconds before the break YouTube wants to be asked.
    pub early: f64,
    token: Option<String>,
    video_id: Option<String>,
    index: u64,
    position: Option<String>,
    is_proxied: bool,
}

struct Reader<'a> {
    duration: f64,
    user_agent: &'static str,
    config: &'a Arc<Config>,
}

impl YouTube {
    // `position` is where the video is now. `nonce` is the one that this playback's reports use.
    pub async fn ad_break(
        &self,
        player: &Player,
        request: &BreakRequest,
        place: BreakPlace,
        position: f64,
        nonce: &str,
    ) -> Result<Vec<Ad>> {
        let body = request.body(player, place, position, nonce);
        let answer = self.tv(player.user_agent, "player/ad_break", body, &player.config);
        let answer = answer.await.context("asking YouTube for the ads")?;
        Ok(answered_ads(&answer, player.user_agent, &player.config))
    }
}

pub(crate) fn read(
    response: &Value,
    duration: f64,
    user_agent: &'static str,
    config: &Arc<Config>,
) -> Vec<PlannedBreak> {
    let reader = Reader { duration, user_agent, config };
    let mut breaks = BTreeMap::new();
    let placements = array(&response["adPlacements"]).iter().map(|placement| &placement["adPlacementRenderer"]);
    for placement in placements.take(MAX_BREAKS) {
        if let Some((key, read)) = reader.placement(placement) {
            merge(&mut breaks, key, read);
        }
    }
    // YouTube can send the same break both ways.
    let mut slots = BTreeMap::new();
    for slot in array(&response["adSlots"]).iter().take(MAX_BREAKS) {
        if let Some((key, read)) = reader.slot(&slot["adSlotRenderer"]) {
            merge(&mut slots, key, read);
        }
    }
    for (key, slot) in slots {
        breaks.entry(key).or_insert(slot);
    }
    breaks.into_values().collect()
}

// Two parts of one break start at the same time.
fn merge(breaks: &mut BTreeMap<u64, PlannedBreak>, key: u64, read: PlannedBreak) {
    match breaks.get_mut(&key) {
        Some(known) => {
            known.ads.extend(read.ads);
            known.ads.truncate(MAX_ADS);
            known.request = known.request.take().or(read.request);
        }
        None => {
            breaks.insert(key, read);
        }
    }
}

fn answered_ads(answer: &Value, user_agent: &'static str, config: &Arc<Config>) -> Vec<Ad> {
    if answer["adThrottled"] == true {
        return Vec::new();
    }
    let reader = Reader { duration: 0.0, user_agent, config };
    let mut renderers = Vec::new();
    for placement in array(&answer["playerAds"]) {
        video_ads(&placement["adPlacementRenderer"]["renderer"], &mut renderers);
    }
    if renderers.is_empty() {
        for slot in array(&answer["adSlots"]) {
            slot_ads(&slot["adSlotRenderer"], &mut renderers);
        }
    }
    reader.ads(renderers)
}

impl Reader<'_> {
    fn placement(&self, placement: &Value) -> Option<(u64, PlannedBreak)> {
        let config = &placement["config"]["adPlacementConfig"];
        let (key, place) = match config["kind"].as_str()? {
            "AD_PLACEMENT_KIND_MILLISECONDS" => self.during(&config["adTimeOffset"])?,
            "AD_PLACEMENT_KIND_END" => (u64::MAX, BreakPlace::AfterVideo),
            _ => return None,
        };
        let mut renderers = Vec::new();
        video_ads(&placement["renderer"], &mut renderers);
        let request = BreakRequest::read(&placement["renderer"]["adBreakServiceRenderer"]);
        let is_marked = config["hideCueRangeMarker"] != true;
        self.planned(key, place, renderers, request, is_marked)
    }

    fn slot(&self, slot: &Value) -> Option<(u64, PlannedBreak)> {
        let (key, place) = match slot["adSlotMetadata"]["triggerEvent"].as_str()? {
            "SLOT_TRIGGER_EVENT_CONTENT_OFFSET" => self.during(&slot["slotEntryTrigger"]["mediaTimeRangeTrigger"])?,
            "SLOT_TRIGGER_EVENT_AFTER_CONTENT" => (u64::MAX, BreakPlace::AfterVideo),
            _ => return None,
        };
        let mut renderers = Vec::new();
        slot_ads(slot, &mut renderers);
        self.planned(key, place, renderers, None, true)
    }

    fn planned(
        &self,
        key: u64,
        place: BreakPlace,
        renderers: Vec<&Value>,
        request: Option<BreakRequest>,
        is_marked: bool,
    ) -> Option<(u64, PlannedBreak)> {
        let ads = self.ads(renderers);
        // Banners and surveys have neither.
        let has_ads = !ads.is_empty() || request.is_some();
        has_ads.then_some((key, PlannedBreak { place, ads, request, is_marked }))
    }

    // An end of -1 is the video's end.
    #[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "checked to be a time")]
    fn during(&self, offsets: &Value) -> Option<(u64, BreakPlace)> {
        let millis = |key: &str| number(&offsets[key]).filter(|millis| millis.is_finite());
        let start = millis("offsetStartMilliseconds").filter(|&start| start >= 0.0)?;
        let end = match millis("offsetEndMilliseconds")? {
            end if end < 0.0 => self.duration,
            end => end / 1000.0,
        };
        let place = BreakPlace::During { start: start / 1000.0, end };
        (start / 1000.0 <= end).then_some((start as u64, place))
    }

    fn ads(&self, renderers: Vec<&Value>) -> Vec<Ad> {
        renderers.into_iter().take(MAX_ADS).map(|ad| Ad::read(ad, self.user_agent, self.config)).collect()
    }
}

fn video_ads<'a>(renderer: &'a Value, ads: &mut Vec<&'a Value>) {
    let sequence = array(&renderer["linearAdSequenceRenderer"]["linearAds"]);
    let videos = [renderer].into_iter().chain(sequence).map(|ad| &ad["instreamVideoAdRenderer"]);
    ads.extend(videos.filter(|ad| ad.is_object()));
}

fn slot_ads<'a>(slot: &'a Value, ads: &mut Vec<&'a Value>) {
    let layout = &slot["fulfillmentContent"]["fulfilledLayout"];
    let content = &layout["playerBytesAdLayoutRenderer"]["renderingContent"];
    video_ads(content, ads);
    for sequence in [layout, content] {
        for part in array(&sequence["playerBytesSequentialLayoutRenderer"]["sequentialLayouts"]) {
            video_ads(&part["playerBytesAdLayoutRenderer"]["renderingContent"], ads);
        }
    }
}

impl BreakRequest {
    // The website no longer opens this address. It sends what's in it to the API.
    fn read(service: &Value) -> Option<Self> {
        let url = own_address(service["getAdBreakUrl"].as_str()?)?;
        let digits = |name: &str| {
            query(&url, name).filter(|value| !value.is_empty() && value.bytes().all(|byte| byte.is_ascii_digit()))
        };
        Some(Self {
            early: number(&service["prefetchMilliseconds"]).filter(|early| early.is_finite()).unwrap_or(0.0).max(0.0)
                / 1000.0,
            token: query(&url, "token"),
            video_id: query(&url, "video_id"),
            index: digits("index").and_then(|index| index.parse().ok()).unwrap_or(1),
            position: digits("m_pos_ms"),
            is_proxied: query(&url, "action_proxy").is_some_and(|value| value.starts_with('1')),
        })
    }

    fn body(&self, player: &Player, place: BreakPlace, position: f64, nonce: &str) -> Value {
        let millis = |seconds: f64| format!("{:.0}", seconds.max(0.0) * 1000.0);
        let start = match place {
            BreakPlace::During { start, .. } => start,
            BreakPlace::AfterVideo => player.duration,
        };
        let playback = json!({"contentPlaybackContext": {"signatureTimestamp": player.script.signature_timestamp}});
        json!({
            "params": self.token.as_deref().unwrap_or_default(),
            "videoId": self.video_id.as_ref().unwrap_or(&player.video_id),
            "adBlock": self.index,
            "breakIndex": self.index,
            "breakPositionMs": self.position.clone().unwrap_or_else(|| millis(start)),
            "currentMediaTimeMs": millis(position),
            "clientPlaybackNonce": nonce,
            "topLevelDomain": "www.youtube.com",
            "isProxyAdTagRequest": self.is_proxied,
            "overridePlaybackContext": playback,
        })
    }
}

fn query(url: &Url, name: &str) -> Option<String> {
    url.query_pairs()
        .find(|(key, _)| key == name)
        .map(|(_, value)| value.into_owned())
        .filter(|value| !value.is_empty())
}

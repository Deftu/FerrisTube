use serde_json::Value;

use crate::cards::{self, Card};
use crate::json::{array, find, image, number, text};
use crate::own_host::own_address;
use crate::rich_text::{Target, target};

const MAX_ELEMENTS: usize = 20;
const MAX_VIDEOS: usize = 50;

// Something the channel put over the last seconds of its video.
#[derive(Clone, Debug, PartialEq)]
pub struct EndElement {
    // Shares of the player's width and height, from its top left corner.
    pub left: f32,
    pub top: f32,
    pub width: f32,
    // The width divided by the height, in pixels.
    pub aspect_ratio: f32,
    pub start: f64,
    pub end: f64,
    pub title: String,
    // Views, a description or the number of videos.
    pub details: Option<String>,
    // A video's length.
    pub length: Option<String>,
    // The words on a link's button.
    pub button: Option<String>,
    pub image: Option<String>,
    pub target: EndTarget,
}

#[derive(Clone, Debug, PartialEq)]
pub enum EndTarget {
    Video(String),
    Playlist { id: String, first_video: Option<String> },
    // It has a subscribe button too if `can_subscribe`.
    Channel { id: String, can_subscribe: bool, is_subscribed: bool },
    // Anywhere on the web.
    Link(String),
}

impl EndElement {
    pub(crate) fn read_all(endscreen: &Value) -> Vec<Self> {
        let elements = array(&endscreen["endscreenRenderer"]["elements"]).iter().take(MAX_ELEMENTS);
        elements.filter_map(|element| Self::read(&element["endscreenElementRenderer"])).collect()
    }

    // In pixels of a player of this size: left, top, width and height.
    pub fn bounds(&self, player_width: f32, player_height: f32) -> (f32, f32, f32, f32) {
        let width = self.width * player_width;
        (self.left * player_width, self.top * player_height, width, width / self.aspect_ratio)
    }

    fn read(element: &Value) -> Option<Self> {
        let millis = |key: &str| number(&element[key]).filter(|millis| millis.is_finite() && *millis >= 0.0);
        let (start, end) = (millis("startMs")? / 1000.0, millis("endMs")? / 1000.0);
        let aspect_ratio = float(&element["aspectRatio"]).filter(|ratio| (0.1..=10.0).contains(ratio))?;
        let width = share(&element["width"]).filter(|&width| width > 0.0)?;
        if end <= start {
            return None;
        }
        Some(Self {
            left: share(&element["left"])?,
            top: share(&element["top"])?,
            width,
            aspect_ratio,
            start,
            end,
            title: text(&element["title"])?,
            details: text(&element["metadata"]).or_else(|| text(&element["playlistLength"])),
            length: find(&element["thumbnailOverlays"], "thumbnailOverlayTimeStatusRenderer")
                .and_then(|status| text(&status["text"])),
            button: text(&element["callToAction"]),
            image: image(&element["image"], 480).filter(|image| own_address(image).is_some()),
            target: EndTarget::read(element)?,
        })
    }
}

impl EndTarget {
    fn read(element: &Value) -> Option<Self> {
        let endpoint = &element["endpoint"];
        let watch = &endpoint["watchEndpoint"];
        let subscribe = &element["hovercardButton"]["subscribeButtonRenderer"];
        let style = element["style"].as_str().unwrap_or_default();
        if style == "PLAYLIST" || (watch["playlistId"].is_string() && style != "VIDEO") {
            let id = watch["playlistId"].as_str().or_else(|| endpoint["playlistEndpoint"]["playlistId"].as_str())?;
            return Some(Self::Playlist { id: id.to_owned(), first_video: text(&watch["videoId"]) });
        }
        match target(endpoint, "") {
            Some(Target::Video { video_id, .. }) => Some(Self::Video(video_id)),
            Some(Target::Short(short)) => Some(Self::Video(short.video_id)),
            Some(Target::Channel(id)) => Some(Self::Channel {
                id,
                can_subscribe: subscribe.is_object(),
                is_subscribed: subscribe["subscribed"].as_bool().unwrap_or(false),
            }),
            Some(Target::Web(url)) => Some(Self::Link(url)),
            _ => {
                let id = subscribe["channelId"].as_str()?.to_owned();
                let is_subscribed = subscribe["subscribed"].as_bool().unwrap_or(false);
                Some(Self::Channel { id, can_subscribe: true, is_subscribed })
            }
        }
    }
}

// The grid of videos and playlists that covers the player when the video is over.
pub(crate) fn end_videos(overlays: &Value) -> Vec<Card> {
    let screen = &overlays["playerOverlayRenderer"]["endScreen"]["watchNextEndScreenRenderer"];
    array(&screen["results"])
        .iter()
        .take(MAX_VIDEOS)
        .filter_map(|result| {
            let (name, card) = result.as_object()?.iter().next()?;
            let name = match name.as_str() {
                "endScreenVideoRenderer" => "compactVideoRenderer",
                "endScreenPlaylistRenderer" => "compactPlaylistRenderer",
                name => name,
            };
            cards::read(name, card)
        })
        .collect()
}

#[expect(clippy::cast_possible_truncation, reason = "a place on the screen needs no more precision")]
fn float(value: &Value) -> Option<f32> {
    number(value).map(|number| number as f32).filter(|number| number.is_finite())
}

fn share(value: &Value) -> Option<f32> {
    float(value).map(|share| share.clamp(0.0, 1.0))
}

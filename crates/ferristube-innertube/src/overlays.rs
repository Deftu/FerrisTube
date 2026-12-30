use serde_json::Value;
use url::Url;

use crate::json::{array, image, number, text};
use crate::own_host::own_address;
use crate::rich_text::{Target, target};

const WATERMARK: u64 = 80;
const HELP_HOST: &str = "support.google.com";

// The channel's own small picture over its videos.
#[derive(Clone, Debug, PartialEq)]
pub struct Watermark {
    pub image: String,
    pub channel: String,
    pub name: String,
    pub start: f64,
    pub end: f64,
    pub can_subscribe: bool,
    pub is_subscribed: bool,
}

// "Includes paid promotion"
#[derive(Clone, Debug, PartialEq)]
pub struct PaidPromotion {
    pub text: String,
    // How long it shows, in seconds.
    pub time: f64,
    // Google's page about it.
    pub help: Option<String>,
}

impl Watermark {
    pub(crate) fn read(response: &Value) -> Option<Self> {
        let mut annotations = array(&response["annotations"]).iter();
        let channel = annotations.find_map(|annotation| {
            Some(&annotation["playerAnnotationsExpandedRenderer"]["featuredChannel"])
                .filter(|channel| channel.is_object())
        })?;
        let subscribe = &channel["subscribeButton"]["subscribeButtonRenderer"];
        let id = match target(&channel["navigationEndpoint"], "") {
            Some(Target::Channel(id)) => Some(id),
            _ => subscribe["channelId"].as_str().map(str::to_owned),
        };
        let seconds =
            |key: &str| number(&channel[key]).filter(|millis| millis.is_finite()).map(|millis| millis / 1000.0);
        let (start, end) = (seconds("startTimeMs").unwrap_or(0.0), seconds("endTimeMs")?);
        if end <= start {
            return None;
        }
        Some(Self {
            image: image(&channel["watermark"], WATERMARK).filter(|image| own_address(image).is_some())?,
            channel: id?,
            name: text(&channel["channelName"]).or_else(|| text(&response["videoDetails"]["author"]))?,
            start,
            end,
            can_subscribe: subscribe.is_object(),
            is_subscribed: subscribe["subscribed"].as_bool().unwrap_or(false),
        })
    }
}

impl PaidPromotion {
    pub(crate) fn read(response: &Value) -> Option<Self> {
        let overlay = &response["paidContentOverlay"]["paidContentOverlayRenderer"];
        let endpoint = &overlay["navigationEndpoint"];
        let help = ["urlEndpoint", "webviewEndpoint"].iter().find_map(|kind| endpoint[kind]["url"].as_str());
        let time = number(&overlay["durationMs"]).filter(|millis| millis.is_finite() && *millis > 0.0)? / 1000.0;
        Some(Self { text: text(&overlay["text"])?, time, help: help.filter(|help| is_help(help)).map(str::to_owned) })
    }
}

fn is_help(address: &str) -> bool {
    Url::parse(address).is_ok_and(|url| url.scheme() == "https" && url.host_str() == Some(HELP_HOST))
}

use serde_json::Value;
use url::Url;

use crate::bell::ChannelBell;
use crate::cards::{Card, collect};
use crate::channel::{bell, is_subscribed, is_verified};
use crate::json::{array, find, find_all, image, text};

const AVATAR_WIDTH: u64 = 176;
const BACKDROP_WIDTH: u64 = 600;
const SITE: &str = "https://www.youtube.com";

// What is on top of the results of a search for an artist, in colours of its own.
#[derive(Clone, Debug)]
pub struct Artist {
    pub id: String,
    pub name: String,
    // "@LinkinPark • 25.6M subscribers • 1.2K videos"
    pub facts: Option<String>,
    pub avatar: Option<String>,
    pub backdrop: Option<String>,
    pub is_verified: bool,
    pub is_subscribed: bool,
    pub bell: ChannelBell,
    pub links: Vec<ArtistLink>,
    pub colors: Option<ArtistColors>,
    pub cards: Vec<Card>,
}

#[derive(Clone, Debug)]
pub struct ArtistLink {
    pub label: String,
    pub icon: Option<ArtistIcon>,
    pub url: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ArtistIcon {
    Mix,
    Music,
}

// As 0xAARRGGBB.
#[derive(Clone, Copy, Debug)]
pub struct ArtistColors {
    pub top: u32,
    pub bottom: u32,
    pub text: u32,
    pub outline: u32,
}

impl Artist {
    pub(crate) fn read(item: &Value, response: &Value) -> Option<Self> {
        let card = &item["officialCardViewModel"];
        let view = &card["header"]["pageHeaderViewModel"];
        let title = &view["title"]["dynamicTextViewModel"];
        let opens = |value: &Value| find(value, "browseEndpoint")?["browseId"].as_str().map(str::to_owned);
        let mut parts = Vec::new();
        find_all(&view["metadata"], "metadataParts", &mut parts);
        let facts: Vec<_> = parts.into_iter().flat_map(array).filter_map(|part| text(&part["text"])).collect();
        let mut buttons = Vec::new();
        find_all(&view["actions"], "buttonViewModel", &mut buttons);
        let mut cards = Vec::new();
        collect(&card["contents"], &mut cards);
        Some(Self {
            id: opens(&title["rendererContext"]).or_else(|| opens(view))?,
            name: text(&title["text"])?,
            facts: (!facts.is_empty()).then(|| facts.join(" • ")),
            avatar: find(&view["image"], "image").and_then(|found| image(found, AVATAR_WIDTH)),
            backdrop: find(&view["background"], "image").and_then(|found| image(found, BACKDROP_WIDTH)),
            is_verified: is_verified(&title["text"]),
            is_subscribed: is_subscribed(&view["actions"], response),
            bell: bell(&view["actions"], response),
            links: buttons.iter().filter_map(|button| ArtistLink::read(button)).collect(),
            colors: ArtistColors::read(card, &buttons),
            cards,
        })
    }
}

impl ArtistLink {
    fn read(button: &Value) -> Option<Self> {
        let url = find(&button["onTap"], "webCommandMetadata")?["url"].as_str()?;
        let icon = button["iconName"].as_str().unwrap_or_default();
        Some(Self {
            label: text(&button["title"])?,
            icon: match icon {
                "MIX" => Some(ArtistIcon::Mix),
                _ => icon.starts_with("YOUTUBE_MUSIC").then_some(ArtistIcon::Music),
            },
            url: Url::parse(SITE).ok()?.join(url).ok()?.into(),
        })
    }
}

impl ArtistColors {
    // The website uses the ones for the dark theme everywhere.
    fn read(card: &Value, buttons: &[&Value]) -> Option<Self> {
        let color = |value: &Value| value.as_u64().and_then(|color| u32::try_from(color).ok());
        let button = |name| buttons.iter().find_map(|button| color(&button[name]));
        Some(Self {
            top: color(&card["backgroundColor"]["darkTheme"])?,
            bottom: color(&card["baseBackgroundColor"]["darkTheme"])?,
            text: button("customDarkThemeFontColor")?,
            outline: button("customDarkThemeBorderColor")?,
        })
    }
}

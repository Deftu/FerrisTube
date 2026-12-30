use anyhow::{Context, Result};
use serde_json::{Value, json};
use url::Url;

use crate::api::YouTube;
use crate::explore::{ExplorePage, Topic};
use crate::json::{array, find_all, image, text};

const SITE: &str = "https://www.youtube.com";
const AVATAR_WIDTH: u64 = 88;

#[derive(Clone, Debug, Default)]
pub struct Guide {
    pub subscriptions: Vec<Subscription>,
    // "Explore" and "More from YouTube"
    pub sections: Vec<GuideSection>,
}

#[derive(Clone, Debug)]
pub struct GuideSection {
    pub title: Option<String>,
    pub entries: Vec<GuideEntry>,
}

#[derive(Clone, Debug)]
pub struct GuideEntry {
    pub name: String,
    pub icon: GuideIcon,
    pub target: GuideTarget,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GuideIcon {
    Topic(Topic),
    Playables,
    Premium,
    YouTubeMusic,
    Kids,
    Labs,
}

#[derive(Clone, Debug)]
pub enum GuideTarget {
    Page(ExplorePage),
    // Only the website has it.
    Web(String),
}

#[derive(Clone, Debug)]
pub struct Subscription {
    pub id: String,
    pub name: String,
    pub avatar: Option<String>,
    pub is_live: bool,
    pub has_new: bool,
}

impl YouTube {
    pub async fn guide(&self) -> Result<Guide> {
        let response = self.web("guide", json!({})).await.context("loading the guide")?;
        Ok(Guide::read(&response))
    }
}

impl Guide {
    fn read(response: &Value) -> Self {
        let mut entries = Vec::new();
        // YouTube has two kinds of guide. This also finds the entries that the website keeps behind "Show more".
        for name in ["guideSubscriptionsSectionRenderer", "guideCollapsibleSectionEntryRenderer"] {
            let mut sections = Vec::new();
            find_all(&response["items"], name, &mut sections);
            sections.into_iter().for_each(|section| find_all(section, "guideEntryRenderer", &mut entries));
            if !entries.is_empty() {
                break;
            }
        }
        let sections = array(&response["items"]).iter().filter_map(|item| {
            let section = &item["guideSectionRenderer"];
            let mut entries = Vec::new();
            find_all(&section["items"], "guideEntryRenderer", &mut entries);
            let entries: Vec<_> = entries.into_iter().filter_map(GuideEntry::read).collect();
            (!entries.is_empty()).then(|| GuideSection { title: text(&section["formattedTitle"]), entries })
        });
        Self {
            subscriptions: entries.into_iter().filter_map(Subscription::read).collect(),
            sections: sections.collect(),
        }
    }
}

impl GuideEntry {
    // Nothing for an entry that the app has already, or that it leaves out.
    fn read(entry: &Value) -> Option<Self> {
        let name = text(&entry["formattedTitle"])?;
        let endpoint = &entry["navigationEndpoint"];
        if let Some(page) = ExplorePage::read(endpoint)
            && let Some(topic) = page.topic()
        {
            return Some(Self { name, icon: GuideIcon::Topic(topic), target: GuideTarget::Page(page) });
        }
        let addresses = [&endpoint["urlEndpoint"]["url"], &endpoint["commandMetadata"]["webCommandMetadata"]["url"]];
        let address = addresses.into_iter().find_map(Value::as_str)?;
        let url = Url::parse(SITE).and_then(|site| site.join(address)).ok()?;
        let icon = match (url.host_str()?.trim_start_matches("www."), url.path().trim_matches('/')) {
            ("youtube.com", "playables") => GuideIcon::Playables,
            ("youtube.com", "premium") => GuideIcon::Premium,
            ("youtube.com", "labs") => GuideIcon::Labs,
            ("music.youtube.com", _) => GuideIcon::YouTubeMusic,
            ("youtubekids.com", _) => GuideIcon::Kids,
            _ => return None,
        };
        Some(Self { name, icon, target: GuideTarget::Web(url.into()) })
    }
}

impl Subscription {
    fn read(entry: &Value) -> Option<Self> {
        // The section also has entries for pages that aren't a channel, and one for the person's own.
        let id =
            entry["navigationEndpoint"]["browseEndpoint"]["browseId"].as_str().filter(|id| id.starts_with("UC"))?;
        let badges = &entry["badges"];
        Some(Self {
            id: id.to_owned(),
            name: text(&entry["formattedTitle"])?,
            avatar: Some(image(&entry["thumbnail"], AVATAR_WIDTH)?),
            is_live: badges["liveBroadcasting"] == true,
            has_new: entry["presentationStyle"] == "GUIDE_ENTRY_PRESENTATION_STYLE_NEW_CONTENT",
        })
    }
}

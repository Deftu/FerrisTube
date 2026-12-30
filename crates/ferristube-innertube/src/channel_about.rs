use anyhow::{Context, Result};
use serde_json::{Value, json};

use crate::api::YouTube;
use crate::flag::ReportForm;
use crate::json::{array, find, text};
use crate::rich_text::{RichText, Target};

#[derive(Clone, Debug, Default)]
pub struct ChannelAbout {
    pub description: Option<String>,
    // Only artists have one.
    pub biography: Option<String>,
    // Titles and where they lead.
    pub links: Vec<(String, ChannelLink)>,
    pub address: Option<String>,
    pub country: Option<String>,
    pub joined: Option<String>,
    pub subscribers: Option<String>,
    pub videos: Option<String>,
    pub views: Option<String>,
    pub report: Option<ReportForm>,
}

#[derive(Clone, Debug)]
pub struct ChannelLink {
    pub label: String,
    pub url: String,
}

impl YouTube {
    // `token` comes from `ChannelPage::about`.
    pub async fn channel_about(&self, token: &str) -> Result<ChannelAbout> {
        let response = self.web("browse", json!({"continuation": token})).await.context("loading about a channel")?;
        let received = &response["onResponseReceivedEndpoints"];
        let about = find(received, "aboutChannelViewModel").map(ChannelAbout::read);
        about
            .map(|about| ChannelAbout { report: ReportForm::of_command(received), ..about })
            .context("YouTube sent nothing about this channel")
    }
}

impl ChannelAbout {
    fn read(about: &Value) -> Self {
        let read = |name: &str| text(&about[name]).filter(|text| !text.trim().is_empty());
        Self {
            description: read("description"),
            biography: read("artistBio"),
            links: array(&about["links"]).iter().filter_map(link).collect(),
            address: read("displayCanonicalChannelUrl").or_else(|| read("canonicalChannelUrl")),
            country: read("country"),
            joined: read("joinedDateText"),
            subscribers: read("subscriberCountText"),
            videos: read("videoCountText"),
            views: read("viewCountText"),
            report: None,
        }
    }
}

fn link(link: &Value) -> Option<(String, ChannelLink)> {
    let link = &link["channelExternalLinkViewModel"];
    Some((text(&link["title"])?, ChannelLink::read(&link["link"])?))
}

impl ChannelLink {
    pub(crate) fn read(link: &Value) -> Option<Self> {
        let link = RichText::read(link);
        let url = link.links.iter().find_map(|link| match &link.target {
            Target::Web(url) => Some(url.clone()),
            _ => None,
        })?;
        Some(Self { label: link.text.trim().to_owned(), url })
    }
}

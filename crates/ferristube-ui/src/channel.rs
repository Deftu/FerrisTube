use ferristube_innertube::{BellLevel, ChannelAbout, ReportForm};
use gpui::SharedString;

use crate::icons::Icon;

// How the params of the Shorts tab begin, in every language.
const SHORTS_TAB: &str = "EgZzaG9ydHP";

pub fn is_shorts_tab(params: &str) -> bool {
    params.starts_with(SHORTS_TAB)
}

pub fn bell_icon(level: Option<BellLevel>) -> Icon {
    match level {
        Some(BellLevel::All) => Icon::NotificationsActive,
        Some(BellLevel::None) => Icon::NotificationsOff,
        Some(BellLevel::Personalized) | None => Icon::Notifications,
    }
}

// The rest of what a channel says about itself, which is only asked for when someone wants to see it.
pub struct ChannelDetails {
    pub biography: Option<SharedString>,
    pub links: Vec<ChannelAddress>,
    pub facts: Vec<(Icon, SharedString)>,
    pub report: Option<ReportForm>,
}

pub struct ChannelAddress {
    pub title: SharedString,
    pub label: SharedString,
    pub url: SharedString,
}

impl From<ChannelAbout> for ChannelDetails {
    fn from(about: ChannelAbout) -> Self {
        let facts = [
            (Icon::Website, about.address),
            (Icon::Country, about.country),
            (Icon::Info, about.joined),
            (Icon::Account, about.subscribers),
            (Icon::Play, about.videos),
            (Icon::Trending, about.views),
        ];
        let links = about.links.into_iter();
        Self {
            biography: about.biography.map(Into::into),
            links: links
                .map(|(title, link)| ChannelAddress {
                    title: title.into(),
                    label: link.label.into(),
                    url: link.url.into(),
                })
                .collect(),
            report: about.report,
            facts: facts.into_iter().filter_map(|(icon, text)| Some((icon, text?.into()))).collect(),
        }
    }
}

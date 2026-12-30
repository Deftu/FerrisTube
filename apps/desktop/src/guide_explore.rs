use ferristube_innertube::{GuideEntry, GuideIcon, GuideSection, GuideTarget, Topic};
use gpui::SharedString;

use crate::icons::Icon;
use crate::navigation::Place;

// "Explore" or "More from YouTube", as YouTube names and orders them.
pub struct ExploreGroup {
    // YouTube's other apps and offers.
    pub is_more: bool,
    pub title: Option<SharedString>,
    pub entries: Vec<ExploreEntry>,
}

pub struct ExploreEntry {
    pub icon: Icon,
    pub label: SharedString,
    pub target: ExploreTarget,
}

pub enum ExploreTarget {
    Page(Place),
    Web(SharedString),
}

impl ExploreGroup {
    pub fn read(section: GuideSection, is_signed_in: bool) -> Option<Self> {
        // YouTube also sends this entry to those it's of no use to.
        let is_useful = |entry: &GuideEntry| is_signed_in || entry.icon != GuideIcon::Topic(Topic::Memberships);
        let is_more = section.entries.iter().any(|entry| {
            matches!(entry.icon, GuideIcon::Premium | GuideIcon::YouTubeMusic | GuideIcon::Kids | GuideIcon::Labs)
        });
        let entries: Vec<_> = section.entries.into_iter().filter(is_useful).map(ExploreEntry::from).collect();
        (!entries.is_empty()).then(|| Self { is_more, title: section.title.map(Into::into), entries })
    }
}

impl From<GuideEntry> for ExploreEntry {
    fn from(entry: GuideEntry) -> Self {
        let icon = match entry.icon {
            GuideIcon::Topic(Topic::Music) => Icon::Music,
            GuideIcon::Topic(Topic::Charts) => Icon::Trending,
            GuideIcon::Topic(Topic::Live) => Icon::Live,
            GuideIcon::Topic(Topic::Gaming) => Icon::Gaming,
            GuideIcon::Topic(Topic::Podcasts) => Icon::Podcasts,
            GuideIcon::Topic(Topic::Memberships) => Icon::Memberships,
            GuideIcon::Playables => Icon::Playables,
            GuideIcon::Premium => Icon::YouTubePlay,
            GuideIcon::YouTubeMusic => Icon::PlayCircle,
            GuideIcon::Kids => Icon::Kids,
            GuideIcon::Labs => Icon::YouTube,
        };
        let target = match entry.target {
            GuideTarget::Page(page) => ExploreTarget::Page(Place::Explore(page)),
            GuideTarget::Web(url) => ExploreTarget::Web(url.into()),
        };
        Self { icon, label: entry.name.into(), target }
    }
}

impl ExploreEntry {
    // Its tabs and its other pages count too.
    pub fn is_at(&self, place: &Place) -> bool {
        match (&self.target, place) {
            (ExploreTarget::Page(Place::Explore(own)), Place::Explore(open)) => own.id == open.id,
            _ => false,
        }
    }
}

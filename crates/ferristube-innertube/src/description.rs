use serde_json::Value;

use crate::info_cards::{InfoCard, InfoLink, Owner};
use crate::json::{array, find, image, text};
use crate::rich_text::{RichText, Target, target};
use crate::summary::Summary;

// What the open description shows below its text, in YouTube's order.
#[derive(Clone, Debug)]
pub enum DescriptionSection {
    Summary(Summary),
    // The page has these three apart from the description.
    Making,
    Chapters,
    Transcript,
    Album(Album),
    Subjects(Subjects),
    Creator(Creator),
}

// The record that a song is on.
#[derive(Clone, Debug)]
pub struct Album {
    // "Album"
    pub label: Option<String>,
    pub title: String,
    pub artist: Option<String>,
    pub picture: Option<String>,
    pub target: Target,
}

// The music, games, people or places in a video.
#[derive(Clone, Debug)]
pub struct Subjects {
    // "People mentioned"
    pub title: String,
    // "2 people"
    pub subtitle: Option<String>,
    // Where this comes from, and that it can be wrong.
    pub note: RichText,
    pub entries: Vec<SubjectEntry>,
}

#[derive(Clone, Debug)]
pub struct SubjectEntry {
    pub title: String,
    pub subtitle: Option<String>,
    // Of a song, its album.
    pub detail: Option<String>,
    pub picture: Option<String>,
    pub target: Option<Target>,
}

// The channel, with what it links to.
#[derive(Clone, Debug)]
pub struct Creator {
    pub name: String,
    pub channel_id: Option<String>,
    pub subscribers: Option<String>,
    pub avatar: Option<String>,
    pub videos: Option<CreatorPage>,
    pub about: Option<CreatorPage>,
    pub links: Vec<CreatorLink>,
}

#[derive(Clone, Debug)]
pub struct CreatorPage {
    pub label: String,
    // Names the channel's tab.
    pub params: Option<String>,
}

#[derive(Clone, Debug)]
pub struct CreatorLink {
    pub title: String,
    pub url: String,
    pub icon: Option<String>,
}

pub(crate) struct Description {
    pub sections: Vec<DescriptionSection>,
    pub cards: Vec<InfoCard>,
}

impl Description {
    pub(crate) fn read(panels: &Value) -> Self {
        let items =
            find(panels, "structuredDescriptionContentRenderer").map_or(&[][..], |panel| array(&panel["items"]));
        let mut sections: Vec<_> = items.iter().filter_map(DescriptionSection::read).collect();
        let known = [DescriptionSection::Making, DescriptionSection::Chapters, DescriptionSection::Transcript];
        for section in known {
            if !sections.iter().any(|other| std::mem::discriminant(other) == std::mem::discriminant(&section)) {
                sections.push(section);
            }
        }
        let cards = items.iter().map(|item| &item["videoDescriptionInfocardsSectionRenderer"]).flat_map(|section| {
            let name = text(&section["sectionTitle"]).unwrap_or_default();
            let owner = Owner { name: &name, id: channel_id(section) };
            array(&section["infocards"]).iter().filter_map(|card| InfoCard::read(card, owner)).collect::<Vec<_>>()
        });
        Self { cards: cards.collect(), sections }
    }
}

impl DescriptionSection {
    fn read(item: &Value) -> Option<Self> {
        let (name, body) = item.as_object()?.iter().next()?;
        match name.as_str() {
            "expandableMetadataRenderer" => Summary::read(body).map(Self::Summary),
            "howThisWasMadeSectionViewModel" => Some(Self::Making),
            "videoDescriptionTranscriptSectionRenderer" => Some(Self::Transcript),
            "horizontalCardListRenderer" if find(&body["cards"], "macroMarkersListItemRenderer").is_some() => {
                Some(Self::Chapters)
            }
            "horizontalCardListRenderer" => {
                let header = &body["header"]["richListHeaderRenderer"];
                Subjects::new(text(&header["title"]), text(&header["subtitle"]), body, &body["cards"])
                    .map(Self::Subjects)
            }
            "videoAttributesSectionViewModel" => {
                let (title, subtitle) = (text(&body["headerTitle"]), text(&body["headerSubtitle"]));
                Subjects::new(title, subtitle, &body["headerInfoButton"], &body["videoAttributeViewModels"])
                    .map(Self::Subjects)
            }
            "videoDescriptionGamingSectionRenderer" => {
                Subjects::new(text(&body["sectionTitle"]), None, &Value::Null, &body["mediaLockups"])
                    .map(Self::Subjects)
            }
            "itemSectionRenderer" => find(&body["contents"], "cardViewModel").and_then(Album::read).map(Self::Album),
            "videoDescriptionInfocardsSectionRenderer" => Creator::read(body).map(Self::Creator),
            _ => None,
        }
    }
}

impl Album {
    fn read(card: &Value) -> Option<Self> {
        let body = &card["bodyContent"]["heroCardBodyViewModel"];
        let mut rows = find(&body["bodyContent"], "metadataRows").map_or(&[][..], array).iter();
        let mut line = || rows.next().and_then(|row| text(&row["metadataParts"][0]["text"]));
        let (title, artist) = (line()?, line());
        Some(Self {
            label: find(&body["topContent"], "thumbnailBadgeViewModel").and_then(|badge| text(&badge["text"])),
            target: target(&card["rendererContext"]["commandContext"]["onTap"]["innertubeCommand"], &title)?,
            picture: image(&card["background"]["heroCardBackgroundViewModel"]["image"], 0),
            title,
            artist,
        })
    }
}

impl Subjects {
    fn new(title: Option<String>, subtitle: Option<String>, info: &Value, entries: &Value) -> Option<Self> {
        let entries: Vec<_> = array(entries).iter().filter_map(SubjectEntry::read).collect();
        let note = find(info, "basicContentViewModel").map(|content| RichText::read(&content["paragraphs"][0]["text"]));
        Some(Self { title: title?, subtitle, note: note.unwrap_or_default(), entries })
            .filter(|subjects| !subjects.entries.is_empty())
    }
}

impl SubjectEntry {
    fn read(entry: &Value) -> Option<Self> {
        if let Some(link) = InfoLink::read(&entry["mediaLockupRenderer"]) {
            let InfoLink { title, subtitle, picture, target } = link;
            return Some(Self { title, subtitle, detail: None, picture, target: Some(target) });
        }
        let entry = &entry["videoAttributeViewModel"];
        let title = text(&entry["title"])?;
        let command = &entry["rendererContext"]["commandContext"]["onTap"]["innertubeCommand"];
        Some(Self {
            subtitle: text(&entry["subtitle"]),
            detail: text(&entry["secondarySubtitle"]),
            picture: image(&entry["image"], 176),
            target: subject_target(command, &title),
            title,
        })
    }
}

fn subject_target(command: &Value, title: &str) -> Option<Target> {
    let commands = array(&command["commandExecutorCommand"]["commands"]);
    if let Some(found) = commands.iter().chain([command]).find_map(|command| target(command, title)) {
        return Some(found);
    }
    // The website shows a few videos about them beside the page, which are what a search finds.
    let panel = find(command, "showEngagementPanelEndpoint")?;
    let is_search = panel["identifier"]["tag"].as_str().is_some_and(|tag| tag.contains("search_preview"));
    is_search.then(|| Target::Search(title.to_owned()))
}

impl Creator {
    fn read(section: &Value) -> Option<Self> {
        let page = |button: &Value| {
            let button = &button["buttonRenderer"];
            Some(CreatorPage {
                label: text(&button["text"])?,
                params: text(&button["command"]["browseEndpoint"]["params"]),
            })
        };
        let link = |button: &Value| {
            let button = &button["buttonViewModel"];
            let Target::Web(url) = target(&button["onTap"]["innertubeCommand"], "")? else { return None };
            Some(CreatorLink { title: text(&button["title"])?, url, icon: text(&button["iconImage"]["url"]) })
        };
        Some(Self {
            name: text(&section["sectionTitle"])?,
            channel_id: channel_id(section).map(str::to_owned),
            subscribers: text(&section["sectionSubtitle"]),
            avatar: image(&section["channelAvatar"], 88),
            videos: page(&section["creatorVideosButton"]),
            about: page(&section["creatorAboutButton"]),
            links: array(&section["creatorCustomUrlButtons"]).iter().filter_map(link).collect(),
        })
    }
}

fn channel_id(section: &Value) -> Option<&str> {
    section["channelEndpoint"]["browseEndpoint"]["browseId"].as_str()
}

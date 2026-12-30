use serde_json::Value;

use crate::cards::{Card, FoundPlaylist, FoundVideo, collect, join, views_length};
use crate::json::{array, find, image, number, text};
use crate::rich_text::{Target, target};

const DOT: &str = " · ";
const BY: &str = "by ";

// What the channel recommends while its video plays.
#[derive(Clone, Debug, Default)]
pub struct InfoCards {
    // "More from Linkin Park". Nothing if the player has no button for them.
    pub title: Option<String>,
    pub cards: Vec<InfoCard>,
    pub teasers: Vec<Teaser>,
}

#[derive(Clone, Debug)]
pub enum InfoCard {
    Card(Box<Card>),
    Link(InfoLink),
}

// To a website, a channel or anything else that is no video.
#[derive(Clone, Debug)]
pub struct InfoLink {
    pub title: String,
    pub subtitle: Option<String>,
    pub picture: Option<String>,
    pub target: Target,
}

// Shown over the video for a moment. Times are in seconds.
#[derive(Clone, Debug)]
pub struct Teaser {
    pub text: String,
    pub avatar: Option<String>,
    pub start: f64,
    pub length: f64,
}

// The channel that the cards belong to.
#[derive(Clone, Copy)]
pub(crate) struct Owner<'a> {
    pub name: &'a str,
    pub id: Option<&'a str>,
}

impl InfoCards {
    pub(crate) fn read(response: &Value, cards: Vec<InfoCard>) -> Self {
        let Some(collection) = find(&response["cards"], "cardCollectionRenderer").or_else(|| {
            let cards = &response["cards"];
            cards["cards"].is_array().then_some(cards)
        }) else {
            return Self { cards, ..Self::default() };
        };
        Self {
            title: text(&collection["headerText"]).filter(|_| !cards.is_empty()),
            teasers: array(&collection["cards"]).iter().flat_map(Teaser::read).collect(),
            cards,
        }
    }
}

impl InfoCard {
    pub(crate) fn read(card: &Value, owner: Owner) -> Option<Self> {
        let content = &card["compactInfocardRenderer"]["content"];
        let (name, body) = content.as_object()?.iter().next()?;
        match name.as_str() {
            "structuredDescriptionVideoLockupRenderer" => {
                read_video(body, owner).map(|video| Self::Card(Box::new(Card::Video(video))))
            }
            "structuredDescriptionPlaylistLockupRenderer" => {
                read_playlist(body, owner).map(|playlist| Self::Card(Box::new(Card::Playlist(playlist))))
            }
            _ => {
                let mut cards = Vec::new();
                collect(content, &mut cards);
                cards
                    .into_iter()
                    .next()
                    .map(|card| Self::Card(Box::new(card)))
                    .or_else(|| InfoLink::read(body).map(Self::Link))
            }
        }
    }
}

impl InfoLink {
    pub(crate) fn read(link: &Value) -> Option<Self> {
        let title = text(&link["title"])?;
        let subtitle = [&link["subtitle"], &link["shortBylineText"]].into_iter().find_map(text);
        let picture = [&link["thumbnailDetails"], &link["thumbnail"]].into_iter().find_map(|image_| image(image_, 224));
        let target =
            [&link["endpoint"], &link["navigationEndpoint"]].into_iter().find_map(|command| target(command, &title))?;
        Some(Self { subtitle: subtitle.filter(|text| !text.is_empty()), picture, target, title })
    }
}

impl Teaser {
    fn read(card: &Value) -> impl Iterator<Item = Self> + '_ {
        let card = &card["cardRenderer"];
        let teaser = &card["teaser"]["simpleCardTeaserRenderer"];
        let words = text(&teaser["message"]).filter(|words| !words.is_empty());
        array(&card["cueRanges"]).iter().filter_map(move |range| {
            let seconds = |name: &str| Some(number(&range[name]).filter(|time| time.is_finite())? / 1000.0);
            Some(Self {
                text: words.clone()?,
                avatar: image(&teaser["channelAvatar"], 48),
                start: seconds("startCardActiveMs")?,
                length: seconds("teaserDurationMs").filter(|length| *length > 0.0)?,
            })
        })
    }
}

fn read_video(video: &Value, owner: Owner) -> Option<FoundVideo> {
    let details: Vec<_> =
        text(&video["metadataDetails"]).iter().flat_map(|line| line.split(DOT)).map(str::to_owned).collect();
    let is_live = video["isLiveVideo"].as_bool().unwrap_or(false);
    let status = find(&video["thumbnailOverlays"], "thumbnailOverlayTimeStatusRenderer");
    let (channel, channel_id) = channel(&video["shortBylineText"], owner);
    Some(FoundVideo {
        video_id: text(&video["navigationEndpoint"]["watchEndpoint"]["videoId"])?,
        title: text(&video["title"])?,
        channel,
        channel_id,
        views_length: views_length(&details, is_live),
        details: join(&details),
        length: text(&video["lengthText"]).or_else(|| text(&status?["text"])),
        is_live,
        thumbnail: image(&video["thumbnail"], 224),
        ..FoundVideo::default()
    })
}

fn read_playlist(playlist: &Value, owner: Owner) -> Option<FoundPlaylist> {
    let endpoint = &playlist["navigationEndpoint"]["watchEndpoint"];
    let (channel, channel_id) = channel(&playlist["shortBylineText"], owner);
    Some(FoundPlaylist {
        id: text(&endpoint["playlistId"])?,
        title: text(&playlist["title"])?,
        channel,
        channel_id,
        count: text(&playlist["videoCountShortText"]),
        first_video: text(&endpoint["videoId"]),
        thumbnail: image(&playlist["thumbnail"], 224),
        ..FoundPlaylist::default()
    })
}

// It reads "by Linkin Park" and has no link. In other languages, only the owner's name can be told from the words
// around it.
fn channel(byline: &Value, owner: Owner) -> (Option<String>, Option<String>) {
    let Some(byline) = text(byline).filter(|byline| !byline.is_empty()) else { return (None, None) };
    if !owner.name.is_empty() && byline.contains(owner.name) {
        return (Some(owner.name.to_owned()), owner.id.map(str::to_owned));
    }
    (Some(byline.strip_prefix(BY).map(str::to_owned).unwrap_or(byline)), None)
}

use anyhow::{Context, Result, ensure};
use jiff::civil::Date;
use serde_json::{Value, json};

use crate::api::YouTube;
use crate::bell::ChannelBell;
use crate::cards::{Card, collect, handle};
use crate::dates::{is_direction_mark, written};
use crate::description::{Description, DescriptionSection};
use crate::end_screen::end_videos;
use crate::feed::Chip;
use crate::info_cards::InfoCards;
use crate::info_panel::{InfoPanel, Making};
use crate::json::{array, find, find_all, image, number, text};
use crate::like_animation::LikeAnimation;
use crate::most_replayed::MostReplayed;
use crate::on_website::OnWebsite;
use crate::playlist::PlaylistPanel;
use crate::rich_text::RichText;
use crate::share::share_code;

// How YouTube begins the description of the songs that it uploads itself, in every language.
const SONG_BY_YOUTUBE: &str = "Provided to YouTube by ";

#[derive(Clone, Debug, Default)]
pub struct Watch {
    pub title: String,
    // False for private and unlisted videos.
    pub is_public: bool,
    // Reads like "2.8B views".
    pub views: Option<String>,
    // Reads like "2,862,645,959 views".
    pub exact_views: Option<String>,
    // Reads like "19 years ago".
    pub date: Option<String>,
    // Reads like "Mar 5, 2007".
    pub exact_date: Option<String>,
    // The same day. Missing where a language writes the month as a word.
    pub published: Option<Date>,
    pub hashtags: RichText,
    pub description: RichText,
    pub likes: Option<String>,
    // The same count with a like of your own in it.
    pub likes_when_liked: Option<String>,
    // Reads like "953 thousand likes".
    pub likes_in_words: Option<String>,
    pub like_status: LikeStatus,
    pub like_animation: Option<LikeAnimation>,
    pub channel: Channel,
    // Nothing when comments are turned off.
    pub comments: Option<String>,
    // Why there are none, in YouTube's words.
    pub comments_message: Option<String>,
    pub related: Related,
    pub playlist: Option<PlaylistPanel>,
    pub steps: Vec<Step>,
    pub up_next: Option<UpNext>,
    // What can be watched next, for the end of the video.
    pub end_videos: Vec<Card>,
    pub most_replayed: Option<MostReplayed>,
    pub chapters: Vec<Chapter>,
    pub info_panels: Vec<InfoPanel>,
    pub making: Option<Making>,
    pub sections: Vec<DescriptionSection>,
    pub cards: InfoCards,
    pub on_website: OnWebsite,
    // Pass it to `YouTube::share_link`.
    pub share_code: Option<String>,
    // Pass it to `YouTube::transcript`.
    pub transcript: Option<String>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum LikeStatus {
    #[default]
    None,
    Liked,
    Disliked,
}

#[derive(Clone, Debug, Default)]
pub struct Channel {
    pub id: String,
    pub name: String,
    // Reads like "@somechannel".
    pub handle: Option<String>,
    pub avatar: Option<String>,
    pub subscribers: Option<String>,
    pub is_verified: bool,
    pub is_subscribed: bool,
    pub bell: ChannelBell,
    // Reads like "Some Channel and 3 more", for a video that several channels made together.
    pub credit: Option<String>,
    // All of them, this one first. Empty for a video by one channel.
    pub collaborators: Vec<Collaborator>,
}

#[derive(Clone, Debug)]
pub struct Collaborator {
    pub id: String,
    pub name: String,
    pub avatar: Option<String>,
    // Reads like "@somechannel • 1.8K subscribers".
    pub details: Option<String>,
    pub is_verified: bool,
    // Nothing where YouTube doesn't say, as on a card.
    pub is_subscribed: Option<bool>,
}

#[derive(Clone, Debug, Default)]
pub struct Related {
    pub cards: Vec<Card>,
    // Only on the first page.
    pub chips: Vec<Chip>,
    pub next: Option<String>,
}

// What plays after this video, with the playlist's loop and shuffle on or off.
#[derive(Clone, Debug)]
pub struct Step {
    pub is_looped: bool,
    pub is_shuffled: bool,
    pub video_id: String,
    pub playlist: Option<String>,
    // Keeps a shuffled playlist in the same order. Pass it to `YouTube::watch_page`.
    pub params: Option<String>,
}

// Shown over the player when the video ends.
#[derive(Clone, Debug)]
pub struct UpNext {
    pub video_id: String,
    pub title: String,
    pub channel: Option<String>,
    pub details: Option<String>,
    pub thumbnail: Option<String>,
    pub seconds: Option<u32>,
}

#[derive(Clone, Debug)]
pub struct Chapter {
    pub title: String,
    pub time: String,
    pub start: f64,
    pub thumbnail: Option<String>,
}

#[derive(Clone, Debug)]
pub struct TranscriptLine {
    pub text: String,
    pub time: String,
    pub start: f64,
}

impl YouTube {
    // `params` comes from `Step::params`.
    pub async fn watch_page(&self, video_id: &str, playlist: Option<&str>, params: Option<&str>) -> Result<Watch> {
        let mut body = self.about_video(video_id);
        for (name, value) in [("playlistId", playlist), ("params", params)] {
            if let Some(value) = value {
                body[name] = json!(value);
            }
        }
        let response = self.web("next", body).await.context("loading the video's page")?;
        Ok(Watch::read(&response))
    }

    // `token` comes from `Related::next` or `Chip::token`.
    pub async fn more_related(&self, token: &str) -> Result<Related> {
        let response = self.web("next", json!({"continuation": token})).await.context("loading related videos")?;
        let mut added = Vec::new();
        find_all(&response["onResponseReceivedEndpoints"], "continuationItems", &mut added);
        let mut related = Related::default();
        added.into_iter().for_each(|items| related.add(items));
        Ok(related)
    }

    pub async fn transcript(&self, params: &str) -> Result<Vec<TranscriptLine>> {
        // YouTube refuses `get_transcript`, which its pages still mention.
        let body = json!({"panelId": "PAmodern_transcript_view", "params": params});
        let response = self.web("get_panel", body).await.context("loading the transcript")?;
        let mut segments = Vec::new();
        find_all(&response["content"], "macroMarkersPanelItemViewModel", &mut segments);
        let lines: Vec<_> = segments.into_iter().filter_map(TranscriptLine::read).collect();
        ensure!(!lines.is_empty(), "YouTube sent an empty transcript");
        Ok(lines)
    }
}

impl Watch {
    pub(crate) fn read(response: &Value) -> Self {
        let page = &response["contents"]["twoColumnWatchNextResults"];
        let primary = find(&page["results"], "videoPrimaryInfoRenderer").unwrap_or(&Value::Null);
        let secondary = find(&page["results"], "videoSecondaryInfoRenderer").unwrap_or(&Value::Null);
        let views = &primary["viewCount"]["videoViewCountRenderer"];
        let exact_views = text(&views["viewCount"]);
        let likes = find(primary, "likeButtonViewModel").unwrap_or(&Value::Null);
        let likes_on = |side: &str| text(&find(likes, side)?["buttonViewModel"]["title"]);
        let panels = &response["engagementPanels"];
        let mut related = Related::default();
        related.add(&page["secondaryResults"]);
        let details = Description::read(panels);
        let exact_date = text(&primary["dateText"]);

        Self {
            title: text(&primary["title"]).unwrap_or_default(),
            is_public: primary["title"].is_object() && !has_privacy_badge(&primary["badges"]),
            views: text(&views["shortViewCount"])
                .or_else(|| short_views(&text(&views["extraShortViewCount"])?, exact_views.as_deref()?))
                .or_else(|| exact_views.clone()),
            exact_views,
            date: text(&primary["relativeDateText"]).or_else(|| text(&primary["dateText"])),
            published: exact_date.as_deref().and_then(|date| written(date, &shown_day(panels))),
            exact_date,
            hashtags: RichText::read(&primary["superTitleLink"]),
            description: RichText::read(match &secondary["attributedDescription"] {
                Value::Null => &secondary["description"],
                attributed => attributed,
            }),
            likes: likes_on("defaultButtonViewModel"),
            likes_when_liked: likes_on("toggledButtonViewModel"),
            likes_in_words: find(panels, "videoDescriptionHeaderRenderer")
                .and_then(|header| text(&header["factoid"][0]["factoidRenderer"]["accessibilityText"])),
            like_status: match find(likes, "likeStatus").and_then(Value::as_str) {
                Some("LIKE") => LikeStatus::Liked,
                Some("DISLIKE") => LikeStatus::Disliked,
                _ => LikeStatus::None,
            },
            like_animation: LikeAnimation::read(response),
            channel: Channel::read(secondary),
            comments: comments_section(&page["results"])
                .and_then(|section| Some(find(section, "token")?.as_str()?.to_owned())),
            comments_message: comments_section(&page["results"]).and_then(comments_message),
            related,
            playlist: PlaylistPanel::read(&page["playlist"]["playlist"]),
            steps: array(&page["autoplay"]["autoplay"]["sets"]).iter().filter_map(Step::read).collect(),
            up_next: find(&response["playerOverlays"], "playerOverlayAutoplayRenderer").and_then(UpNext::read),
            end_videos: end_videos(&response["playerOverlays"]),
            most_replayed: MostReplayed::read(response),
            chapters: chapters(panels),
            info_panels: InfoPanel::read_all(&page["results"]),
            making: Making::read(panels),
            sections: details.sections,
            cards: InfoCards::read(response, details.cards),
            on_website: OnWebsite::read(&page["results"], primary, secondary),
            share_code: share_code(response),
            transcript: find(panels, "videoDescriptionTranscriptSectionRenderer")
                .and_then(|section| text(&find(section, "globalConfiguration")?["params"])),
        }
    }

    // A song or a music video, however long, as far as this page shows it in every language.
    pub fn is_music(&self) -> bool {
        self.like_animation.as_ref().is_some_and(|animation| animation.theme == "music")
            || self.description.text.starts_with(SONG_BY_YOUTUBE)
    }
}

// How the description writes the day, without the year. A video from today has its age there instead.
fn shown_day(panels: &Value) -> String {
    let header = find(panels, "videoDescriptionHeaderRenderer").unwrap_or(&Value::Null);
    let last = array(&header["factoid"]).last().map(|fact| &fact["factoidRenderer"]["label"]);
    last.and_then(text).unwrap_or_default()
}

fn has_privacy_badge(badges: &Value) -> bool {
    let mut icons = Vec::new();
    find_all(badges, "iconType", &mut icons);
    icons.iter().filter_map(|icon| icon.as_str()).any(|icon| icon.starts_with("PRIVACY_") && icon != "PRIVACY_PUBLIC")
}

fn handle_in(details: &str) -> Option<String> {
    details.split(" • ").find(|part| part.starts_with('@')).map(str::to_owned)
}

impl Channel {
    fn read(secondary: &Value) -> Self {
        let owner = &secondary["owner"]["videoOwnerRenderer"];
        let subscribe = &secondary["subscribeButton"]["subscribeButtonRenderer"];
        let collaborators = Collaborator::read_all(owner);
        if let Some(first) = collaborators.first() {
            let subscribers = first.details.as_ref().and_then(|details| details.rsplit_once(" • "));
            return Self {
                id: first.id.clone(),
                name: first.name.clone(),
                handle: first.details.as_ref().and_then(|details| handle_in(details)),
                avatar: first.avatar.clone(),
                subscribers: subscribers.map(|(_, subscribers)| subscribers.to_owned()),
                is_verified: first.is_verified,
                is_subscribed: first.is_subscribed.unwrap_or(false),
                bell: ChannelBell::default(),
                credit: text(&owner["attributedTitle"]),
                collaborators,
            };
        }
        Self {
            id: subscribe["channelId"]
                .as_str()
                .or_else(|| owner["navigationEndpoint"]["browseEndpoint"]["browseId"].as_str())
                .unwrap_or_default()
                .to_owned(),
            name: text(&owner["title"]).unwrap_or_default(),
            handle: handle(owner),
            avatar: image(&owner["thumbnail"], 80),
            subscribers: text(&owner["subscriberCountText"]),
            is_verified: array(&owner["badges"]).iter().any(|badge| {
                let style = badge["metadataBadgeRenderer"]["style"].as_str().unwrap_or_default();
                style.contains("VERIFIED")
            }),
            is_subscribed: subscribe["subscribed"].as_bool().unwrap_or(false),
            bell: ChannelBell::of_button(subscribe),
            credit: None,
            collaborators: Vec::new(),
        }
    }
}

impl Collaborator {
    // They are in the window that a click on the names opens.
    fn read_all(owner: &Value) -> Vec<Self> {
        if text(&owner["title"]).is_some() {
            return Vec::new();
        }
        Self::find_all(&owner["navigationEndpoint"])
    }

    // On a card, the window opens from its picture.
    pub(crate) fn find_all(value: &Value) -> Vec<Self> {
        let items = find(value, "showDialogCommand").and_then(|dialog| find(dialog, "listItems"));
        items.map_or(&[][..], array).iter().filter_map(|item| Self::read(&item["listItemViewModel"])).collect()
    }

    fn read(item: &Value) -> Option<Self> {
        let title = &item["title"];
        let mut icons = Vec::new();
        find_all(title, "imageName", &mut icons);
        let picture = find(&item["leadingAccessory"], "avatarViewModel").map(|avatar| &avatar["image"]);
        let state = find(&item["trailingButtons"], "subscribeState");
        Some(Self {
            // On a card, the whole row is the link.
            id: find(title, "browseId").or_else(|| find(&item["rendererContext"], "browseId"))?.as_str()?.to_owned(),
            name: text(title)?,
            avatar: picture.and_then(|picture| image(picture, 80)),
            details: text(&item["subtitle"]).map(|details| details.replace(is_direction_mark, "")),
            is_verified: icons.iter().any(|icon| *icon == "CHECK_CIRCLE_FILLED" || *icon == "AUDIO_BADGE"),
            is_subscribed: state.and_then(|state| state["subscribed"].as_bool()),
        })
    }
}

impl Related {
    fn add(&mut self, results: &Value) {
        collect(results, &mut self.cards);
        let mut chips = Vec::new();
        find_all(results, "chipCloudChipRenderer", &mut chips);
        self.chips.extend(chips.into_iter().filter_map(|chip| {
            Some(Chip {
                name: text(&chip["text"])?,
                token: find(&chip["navigationEndpoint"], "token").and_then(text),
                is_selected: chip["isSelected"].as_bool().unwrap_or(false),
            })
        }));
        let mut ends = Vec::new();
        find_all(results, "continuationItemRenderer", &mut ends);
        self.next = ends.last().and_then(|end| find(end, "token")).and_then(text);
    }
}

impl Step {
    fn read(set: &Value) -> Option<Self> {
        let mode = set["mode"].as_str()?;
        let endpoint = [&set["nextButtonVideo"], &set["autoplayVideo"]]
            .into_iter()
            .map(|command| &command["watchEndpoint"])
            .find(|endpoint| endpoint["videoId"].is_string())?;
        Some(Self {
            is_looped: mode.starts_with("LOOP"),
            is_shuffled: mode.ends_with("SHUFFLE"),
            video_id: text(&endpoint["videoId"])?,
            playlist: text(&endpoint["playlistId"]),
            params: text(&endpoint["params"]),
        })
    }
}

impl UpNext {
    fn read(overlay: &Value) -> Option<Self> {
        let details: Vec<_> =
            [&overlay["shortViewCountText"], &overlay["publishedTimeText"]].into_iter().filter_map(text).collect();
        Some(Self {
            video_id: text(&overlay["videoId"])?,
            title: text(&overlay["videoTitle"])?,
            channel: text(&overlay["byline"]),
            details: (!details.is_empty()).then(|| details.join(" • ")),
            thumbnail: image(&overlay["background"], 336),
            seconds: overlay["countDownSecs"].as_u64().and_then(|seconds| u32::try_from(seconds).ok()),
        })
    }
}

impl TranscriptLine {
    fn read(item: &Value) -> Option<Self> {
        let segment = find(&item["item"], "transcriptSegmentViewModel")?;
        // Left out for a line at the very start.
        let start = &item["onTap"]["innertubeCommand"]["watchEndpoint"]["startTimeSeconds"];
        Some(Self {
            text: text(&segment["simpleText"])?,
            time: text(&segment["timestamp"])?,
            start: if start.is_null() { 0.0 } else { number(start).filter(|start| start.is_finite())? },
        })
    }
}

// Music videos only have "2.8B" and "2,862,645,959 views". Some languages put words before the number.
fn short_views(count: &str, exact: &str) -> Option<String> {
    let start = exact.find(char::is_numeric)?;
    let (end, last) = exact.char_indices().rfind(|(_, letter)| letter.is_numeric())?;
    Some(format!("{}{count}{}", &exact[..start], &exact[end + last.len_utf8()..]))
}

// Without the link to a help page behind it.
fn comments_message(section: &Value) -> Option<String> {
    let message = &find(section, "messageRenderer")?["text"];
    let words = array(&message["runs"]).iter().filter(|run| run["navigationEndpoint"].is_null());
    let words: String = words.filter_map(|run| run["text"].as_str()).collect();
    if words.trim().is_empty() { text(message) } else { Some(words.trim().to_owned()) }
}

fn comments_section(results: &Value) -> Option<&Value> {
    let mut sections = Vec::new();
    find_all(results, "itemSectionRenderer", &mut sections);
    sections.into_iter().find(|section| section["sectionIdentifier"] == "comment-item-section")
}

// The description panel has them too, so only one panel is read.
fn chapters(panels: &Value) -> Vec<Chapter> {
    let panel = array(panels).iter().map(|panel| &panel["engagementPanelSectionListRenderer"]).find(|panel| {
        let id = panel["targetId"].as_str().or_else(|| panel["panelIdentifier"].as_str()).unwrap_or_default();
        id.starts_with("engagement-panel-macro-markers")
    });
    let mut markers = Vec::new();
    find_all(panel.unwrap_or(&Value::Null), "macroMarkersListItemRenderer", &mut markers);
    let read = |marker: &Value| {
        let start = find(&marker["onTap"], "watchEndpoint")
            .and_then(|endpoint| number(&endpoint["startTimeSeconds"]))
            .filter(|start| start.is_finite())?;
        Some(Chapter {
            title: text(&marker["title"])?,
            time: text(&marker["timeDescription"])?,
            start,
            thumbnail: image(&marker["thumbnail"], 168),
        })
    };
    markers.into_iter().filter_map(read).collect()
}

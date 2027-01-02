use anyhow::{Context, Result};
use serde_json::{Value, json};

use crate::api::YouTube;
use crate::cards::{self, Card, FoundPlaylist, FoundVideo};
use crate::flag::ReportForm;
use crate::json::{array, find, find_all, image, number, text};
use crate::rich_text::RichText;
use crate::translate::TranslateOffer;
use crate::watch::LikeStatus;

const AVATAR_WIDTH: u64 = 76;
const PICTURE_WIDTH: u64 = 640;
const CHOICE_WIDTH: u64 = 240;
const BADGE_WIDTH: u64 = 32;
const PAGE: &str = "FEpost_detail";

// Something a channel wrote, apart from its videos.
#[derive(Clone, Debug, Default)]
pub struct Post {
    pub link: PostLink,
    pub author: String,
    pub channel_id: Option<String>,
    pub avatar: Option<String>,
    pub is_verified: bool,
    pub member: Option<MemberBadge>,
    // Reads like "Members only".
    pub audience: Option<String>,
    pub published: Option<String>,
    pub text: RichText,
    pub translate: Option<TranslateOffer>,
    pub attachment: Option<Attachment>,
    // The post that this one passes on.
    pub shared: Option<Box<Post>>,
    pub rating: LikeStatus,
    pub likes: Option<String>,
    pub comments: Option<String>,
    pub actions: PostActions,
    pub report: Option<ReportForm>,
}

// For `YouTube::act_on_comment`. All of it is missing while signed out.
#[derive(Clone, Debug, Default)]
pub struct PostActions {
    pub like: Option<String>,
    pub unlike: Option<String>,
    pub dislike: Option<String>,
    pub undislike: Option<String>,
}

#[derive(Clone, Debug)]
pub enum Attachment {
    Pictures(Vec<PostPicture>),
    Video(Box<FoundVideo>),
    Playlist(Box<FoundPlaylist>),
    Poll(Poll),
}

#[derive(Clone, Debug)]
pub struct PostPicture {
    pub url: String,
    // The largest one there is.
    pub full: String,
    pub width: u64,
    pub height: u64,
}

// A quiz is a poll with a right answer.
#[derive(Clone, Debug)]
pub struct Poll {
    pub choices: Vec<PollChoice>,
    // Reads like "12K votes".
    pub votes: Option<String>,
    pub is_quiz: bool,
}

#[derive(Clone, Debug, Default)]
pub struct PollChoice {
    pub text: String,
    pub picture: Option<String>,
    pub is_chosen: bool,
    // Only in a quiz.
    pub is_right: bool,
    pub explanation: Option<String>,
    pub share: PollShare,
    // Once this person has picked it.
    pub share_with_yours: PollShare,
    // For `YouTube::act_on_comment`. Missing while signed out, and once nothing can be changed.
    pub choose: Option<String>,
    pub take_back: Option<String>,
}

#[derive(Clone, Debug, Default)]
pub struct PollShare {
    // From 0 to 1.
    pub ratio: f32,
    // Reads like "42%".
    pub label: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct MemberBadge {
    pub picture: Option<String>,
    // Reads like "Member (6 months)".
    pub label: String,
}

#[derive(Clone, Debug, Default)]
pub struct PostLink {
    pub id: String,
    // What YouTube wants with it. A link from elsewhere has none.
    params: Option<String>,
}

#[derive(Clone, Debug, Default)]
pub struct PostPage {
    pub post: Option<Post>,
    // For `YouTube::comments` with `CommentSource::Post`.
    pub comments: Option<String>,
    // What YouTube says when there is no post or no comments.
    pub message: Option<String>,
}

impl PartialEq for PostLink {
    fn eq(&self, other: &Self) -> bool {
        self.id == other.id
    }
}

impl PostLink {
    pub fn from_id(id: impl Into<String>) -> Self {
        Self { id: id.into(), params: None }
    }

    pub fn url(&self) -> String {
        format!("https://www.youtube.com/post/{}", self.id)
    }

    pub(crate) fn read(endpoint: &Value) -> Option<Self> {
        let page = &endpoint["browseEndpoint"];
        if page["browseId"] != PAGE {
            return None;
        }
        let url = page["canonicalBaseUrl"]
            .as_str()
            .or_else(|| endpoint["commandMetadata"]["webCommandMetadata"]["url"].as_str())?;
        let id = url.strip_prefix("/post/")?.split(['?', '/']).next().filter(|id| !id.is_empty())?;
        Some(Self { id: id.to_owned(), params: page["params"].as_str().map(str::to_owned) })
    }
}

impl YouTube {
    pub async fn post_page(&self, link: &PostLink) -> Result<PostPage> {
        let resolved;
        let params = match &link.params {
            Some(params) => params,
            None => {
                let answer = self.web("navigation/resolve_url", json!({"url": link.url()})).await;
                let answer = answer.context("looking for a post")?;
                let page = &answer["endpoint"]["browseEndpoint"];
                if page["browseId"] != PAGE {
                    return Ok(PostPage::default());
                }
                resolved = page["params"].as_str().context("YouTube sent no way to the post")?.to_owned();
                &resolved
            }
        };
        let response = self.web("browse", json!({"browseId": PAGE, "params": params})).await;
        Ok(PostPage::read(&response.context("loading a post")?))
    }
}

impl PostPage {
    fn read(response: &Value) -> Self {
        let mut page = Self::default();
        let mut sections = Vec::new();
        find_all(&response["contents"], "itemSectionRenderer", &mut sections);
        for section in sections {
            for item in array(&section["contents"]) {
                if let Some(post) = item.as_object().and_then(|item| item.iter().find_map(|(k, v)| Post::read(k, v))) {
                    page.post = page.post.or(Some(post));
                } else if let Some(token) = find(&item["continuationItemRenderer"], "token").and_then(Value::as_str) {
                    page.comments = page.comments.or_else(|| Some(token.to_owned()));
                } else if let Some(message) = text(&item["messageRenderer"]["text"]) {
                    page.message = Some(message);
                }
            }
        }
        if page.post.is_none() {
            let alerts = array(&response["alerts"]).iter();
            page.message = alerts.filter_map(|alert| text(find(alert, "text")?)).next().or(page.message);
        }
        page
    }
}

pub(crate) fn is_post(name: &str) -> bool {
    matches!(name, "backstagePostThreadRenderer" | "backstagePostRenderer" | "postRenderer" | "sharedPostRenderer")
}

impl Post {
    // `name` is the key that `post` was found under.
    pub(crate) fn read(name: &str, post: &Value) -> Option<Self> {
        match name {
            "backstagePostThreadRenderer" => {
                post["post"].as_object()?.iter().find_map(|(name, post)| Self::read(name, post))
            }
            "backstagePostRenderer" | "postRenderer" => Self::read_own(post),
            "sharedPostRenderer" => Self::read_shared(post),
            _ => None,
        }
    }

    fn read_own(post: &Value) -> Option<Self> {
        let buttons = &post["actionButtons"]["commentActionButtonsRenderer"];
        let action = |button: &str, command: &str| {
            let button = &buttons[button]["toggleButtonRenderer"][command];
            find(button, "performCommentActionEndpoint")?["action"].as_str().map(str::to_owned)
        };
        let is_on = |button: &str| buttons[button]["toggleButtonRenderer"]["isToggled"] == true;
        let id = post["postId"].as_str()?;
        let content = RichText::read(&post["contentText"]);
        Some(Self {
            link: link_in(post, id),
            author: text(&post["authorText"])?,
            channel_id: channel_id(&post["authorEndpoint"]).or_else(|| channel_id(&post["authorText"])),
            avatar: image(&post["authorThumbnail"], AVATAR_WIDTH),
            is_verified: find(&post["authorCommentBadge"], "iconType")
                .and_then(Value::as_str)
                .is_some_and(|icon| icon.starts_with("CHECK") || icon.contains("ARTIST")),
            member: MemberBadge::read(&post["sponsorCommentBadge"]),
            audience: text(&post["sponsorsOnlyBadge"]["sponsorsOnlyBadgeRenderer"]["label"]),
            published: text(&post["publishedTimeText"]),
            translate: TranslateOffer::of_post(post, &content),
            text: content,
            attachment: Attachment::read(&post["backstageAttachment"]),
            shared: None,
            rating: match post["voteStatus"].as_str() {
                Some("LIKE") => LikeStatus::Liked,
                Some("DISLIKE") => LikeStatus::Disliked,
                _ if is_on("likeButton") => LikeStatus::Liked,
                _ if is_on("dislikeButton") => LikeStatus::Disliked,
                _ => LikeStatus::None,
            },
            likes: text(&post["voteCount"]).filter(|count| !count.trim().is_empty()),
            comments: text(&buttons["replyButton"]["buttonRenderer"]["text"]).filter(|count| !count.trim().is_empty()),
            actions: PostActions {
                like: action("likeButton", "defaultServiceEndpoint"),
                unlike: action("likeButton", "toggledServiceEndpoint"),
                dislike: action("dislikeButton", "defaultServiceEndpoint"),
                undislike: action("dislikeButton", "toggledServiceEndpoint"),
            },
            report: ReportForm::read(&post["actionMenu"]),
        })
    }

    fn read_shared(post: &Value) -> Option<Self> {
        let original = post["originalPost"].as_object()?.iter().find_map(|(name, post)| Self::read(name, post));
        let id = post["postId"].as_str()?;
        Some(Self {
            link: link_in(post, id),
            author: text(&post["displayName"])?,
            channel_id: channel_id(&post["endpoint"]).or_else(|| channel_id(&post["displayName"])),
            avatar: image(&post["thumbnail"], AVATAR_WIDTH),
            published: text(&post["publishedTimeText"]),
            text: RichText::read(&post["content"]),
            shared: original.map(Box::new),
            report: ReportForm::read(&post["actionMenu"]),
            ..Self::default()
        })
    }
}

fn link_in(post: &Value, id: &str) -> PostLink {
    let mut endpoints = Vec::new();
    find_all(&post["publishedTimeText"], "navigationEndpoint", &mut endpoints);
    endpoints.into_iter().find_map(PostLink::read).unwrap_or_else(|| PostLink::from_id(id))
}

fn channel_id(value: &Value) -> Option<String> {
    let id = find(value, "browseId")?.as_str()?;
    id.starts_with("UC").then(|| id.to_owned())
}

impl Attachment {
    fn read(attachment: &Value) -> Option<Self> {
        let (name, content) = attachment.as_object()?.iter().next()?;
        match name.as_str() {
            "backstageImageRenderer" => PostPicture::read(content).map(|picture| Self::Pictures(vec![picture])),
            "postMultiImageRenderer" => {
                let pictures = array(&content["images"]).iter();
                let pictures: Vec<_> =
                    pictures.filter_map(|picture| PostPicture::read(&picture["backstageImageRenderer"])).collect();
                (!pictures.is_empty()).then_some(Self::Pictures(pictures))
            }
            "pollRenderer" => Poll::read(content, false).map(Self::Poll),
            "quizRenderer" => Poll::read(content, true).map(Self::Poll),
            _ => match cards::read(name, content)? {
                // One that was deleted or made private has no title.
                Card::Video(video) if !video.title.is_empty() => Some(Self::Video(Box::new(video))),
                Card::Playlist(playlist) => Some(Self::Playlist(Box::new(playlist))),
                _ => None,
            },
        }
    }
}

impl PostPicture {
    fn read(picture: &Value) -> Option<Self> {
        let sizes = array(&picture["image"]["thumbnails"]);
        let largest = sizes.iter().max_by_key(|size| size["width"].as_u64())?;
        let side = |name: &str| largest[name].as_u64().filter(|side| *side > 0).unwrap_or(1);
        Some(Self {
            url: image(&picture["image"], PICTURE_WIDTH)?,
            full: image(&picture["image"], u64::MAX)?,
            width: side("width"),
            height: side("height"),
        })
    }
}

impl Poll {
    fn read(poll: &Value, is_quiz: bool) -> Option<Self> {
        let choices: Vec<_> = array(&poll["choices"]).iter().filter_map(PollChoice::read).collect();
        let votes = text(&poll["totalVotes"]).filter(|votes| !votes.is_empty());
        (!choices.is_empty()).then_some(Self { choices, votes, is_quiz })
    }
}

impl PollChoice {
    fn read(choice: &Value) -> Option<Self> {
        let action = |command: &str| {
            find(&choice[command], "performCommentActionEndpoint")?["action"].as_str().map(str::to_owned)
        };
        let share = |ratio: &str, percentage: &str| {
            let ratio = [&choice[ratio], &choice["voteRatio"]].into_iter().find_map(number);
            PollShare {
                ratio: ratio.unwrap_or(0.0).clamp(0.0, 1.0) as f32,
                label: [&choice[percentage], &choice["votePercentage"]].into_iter().find_map(text),
            }
        };
        Some(Self {
            text: text(&choice["text"])?,
            picture: image(&choice["image"], CHOICE_WIDTH),
            is_chosen: choice["selected"] == true,
            is_right: choice["isCorrect"] == true,
            explanation: text(&choice["explanation"]).filter(|text| !text.is_empty()),
            share: share("voteRatioIfNotSelected", "votePercentageIfNotSelected"),
            share_with_yours: share("voteRatioIfSelected", "votePercentageIfSelected"),
            choose: action("selectServiceEndpoint"),
            take_back: action("deselectServiceEndpoint"),
        })
    }
}

impl MemberBadge {
    // Takes a `sponsorCommentBadgeRenderer`, or anything around it.
    fn read(badge: &Value) -> Option<Self> {
        let badge = &badge["sponsorCommentBadgeRenderer"];
        Self::new(image(&badge["customBadge"], BADGE_WIDTH), text(&badge["tooltip"]))
    }

    pub(crate) fn of_comment(author: &Value) -> Option<Self> {
        let picture = author["sponsorBadgeUrl"].as_str().filter(|url| !url.is_empty());
        Self::new(picture.map(str::to_owned), text(&author["sponsorBadgeA11y"]))
    }

    fn new(picture: Option<String>, label: Option<String>) -> Option<Self> {
        let label = label.filter(|label| !label.is_empty());
        (picture.is_some() || label.is_some())
            .then(|| Self { picture, label: label.unwrap_or_else(|| "Member".to_owned()) })
    }
}

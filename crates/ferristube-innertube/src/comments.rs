use std::collections::HashMap;

use anyhow::{Context, Result};
use ferristube_account::Identity;
use serde_json::{Value, json};

use crate::api::YouTube;
use crate::config::Config;
use crate::digits::plain_digit;
use crate::edit::EditFailure;
use crate::emoji::EmojiSet;
use crate::flag::ReportForm;
use crate::json::{array, find, image, text};
use crate::posts::MemberBadge;
use crate::rich_text::RichText;
use crate::translate::TranslateOffer;
use crate::watch::LikeStatus;
use crate::words::is_english;

const AVATAR_WIDTH: u64 = 88;
const HIGHLIGHTED: &str = "Highlighted comment";

// What the comments are about, which decides where YouTube keeps them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CommentSource {
    #[default]
    Video,
    Post,
}

impl CommentSource {
    fn endpoint(self) -> &'static str {
        match self {
            Self::Video => "next",
            Self::Post => "browse",
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct Comments {
    // Only on the first page. Reads like "1,234 Comments".
    pub count: Option<String>,
    pub orders: Vec<Order>,
    // Only on the first page, and only where people can comment.
    pub comment_box: Option<CommentBox>,
    pub threads: Vec<Comment>,
    pub next: Option<String>,
}

#[derive(Clone, Debug)]
pub struct Order {
    pub name: String,
    pub description: Option<String>,
    pub token: String,
    pub is_current: bool,
}

#[derive(Clone, Debug)]
pub struct CommentBox {
    pub avatar: Option<String>,
    // Pass it to `YouTube::post_comment`. Nothing while signed out.
    pub params: Option<String>,
    pub emojis: EmojiSet,
}

#[derive(Clone, Debug, Default)]
pub struct Comment {
    pub id: String,
    pub author: String,
    pub channel_id: Option<String>,
    pub avatar: Option<String>,
    pub is_uploader: bool,
    pub is_verified: bool,
    pub member: Option<MemberBadge>,
    // Reads like "Pinned by @name".
    pub pinned: Option<String>,
    // Reads like "Highlighted comment". Only on the one that a link led to.
    pub highlighted: Option<String>,
    pub thanks: Option<SuperThanks>,
    pub heart: Option<Heart>,
    pub published: Option<String>,
    pub content: RichText,
    pub translate: Option<TranslateOffer>,
    pub rating: LikeStatus,
    pub likes: Option<String>,
    // The count once you like it.
    pub likes_with_yours: Option<String>,
    pub reply_count: u32,
    // Reads like "9 replies". Nothing in English, where the apps have their own.
    pub replies_label: Option<String>,
    pub replies: Option<Replies>,
    pub actions: CommentActions,
}

#[derive(Clone, Debug, Default)]
pub struct Replies {
    pub threads: Vec<Comment>,
    // Pass it to `YouTube::comments` to get more replies as `threads`.
    pub next: Option<String>,
}

#[derive(Clone, Debug, Default)]
pub struct Heart {
    pub avatar: Option<String>,
    // Reads like "❤ by @name".
    pub label: Option<String>,
}

// Someone paid to have the comment stand out.
#[derive(Clone, Debug, PartialEq)]
pub struct SuperThanks {
    // Reads like "$5.00".
    pub amount: String,
    // As 0xAARRGGBB.
    pub color: Option<u32>,
    pub text_color: Option<u32>,
}

// What you may do with a comment. All of it is missing while signed out.
#[derive(Clone, Debug, Default)]
pub struct CommentActions {
    // For `YouTube::act_on_comment`.
    pub like: Option<String>,
    pub unlike: Option<String>,
    pub dislike: Option<String>,
    pub undislike: Option<String>,
    pub reply: Option<ReplyAction>,
    pub edit: Option<EditAction>,
    pub delete: Option<DeleteAction>,
    pub report: Option<ReportForm>,
}

#[derive(Clone, Debug)]
pub struct ReplyAction {
    params: String,
    // What the reply starts with.
    pub text: Option<String>,
}

#[derive(Clone, Debug)]
pub struct EditAction {
    params: String,
    is_reply: bool,
    pub text: Option<String>,
}

#[derive(Clone, Debug)]
pub struct DeleteAction {
    pub action: String,
    pub title: Option<String>,
    pub message: Option<String>,
}

#[derive(Clone, Debug)]
pub struct EditedComment {
    pub content: RichText,
    pub published: Option<String>,
}

#[derive(Clone, Debug)]
pub enum CommentAnswer<T = ()> {
    Done(T),
    // With YouTube's reason, if it gave one.
    Refused(Option<String>),
}

type Entities<'a> = HashMap<&'a str, &'a Value>;

impl YouTube {
    // `token` comes from `Watch::comments`, `PostPage::comments`, `Order::token`, `Comments::next` or `Replies::next`.
    pub async fn comments(&self, source: CommentSource, token: &str) -> Result<Comments> {
        let response = self.web(source.endpoint(), json!({"continuation": token})).await.context("loading comments")?;
        let mut comments = Comments::read(&response);
        if is_english(&self.config().await?.language) {
            comments.threads.iter_mut().for_each(Comment::drop_labels);
        }
        Ok(comments)
    }

    async fn comments_as(&self, config: &Config, source: CommentSource, token: &str) -> Result<Comments> {
        let body = json!({"continuation": token});
        let response = self.web_as(config, source.endpoint(), body).await.context("loading comments")?;
        Ok(Comments::read(&response))
    }

    // The person's own comment with this text, if it's from just now and among those that `token` leads to.
    pub async fn posted_just_now(
        &self,
        who: &Identity,
        source: CommentSource,
        token: &str,
        written: &str,
    ) -> Result<Option<Comment>> {
        // Only words say how old a comment is, so this asks in English.
        let page = self.comments_as(&self.config_of(who).await?, source, token).await?;
        let Some(found) = page.threads.into_iter().find(|comment| {
            comment.published.as_deref().is_some_and(is_just_now)
                && comment.actions.edit.is_some()
                && comment.content.is_written_as(written)
        }) else {
            return Ok(None);
        };
        // It's there, whatever happens from here on.
        let own = match self.config().await {
            Ok(own) if !is_english(&own.language) => self.comments(source, token).await.ok(),
            _ => None,
        };
        let own = own.and_then(|page| page.threads.into_iter().find(|comment| comment.id == found.id));
        Ok(Some(own.unwrap_or(found)))
    }

    // Done without a comment when YouTube accepts it but doesn't send it back.
    pub async fn post_comment(
        &self,
        who: &Identity,
        params: &str,
        comment: &str,
    ) -> Result<CommentAnswer<Option<Comment>>, EditFailure> {
        let body = json!({"createCommentParams": params, "commentText": comment});
        let response = self.edit(who, "comment/create_comment", body).await?;
        Ok(CommentAnswer::read_some(&response, posted(&response)))
    }

    pub async fn post_reply(
        &self,
        who: &Identity,
        action: &ReplyAction,
        reply: &str,
    ) -> Result<CommentAnswer<Option<Comment>>, EditFailure> {
        let body = json!({"createReplyParams": action.params, "commentText": reply});
        let response = self.edit(who, "comment/create_comment_reply", body).await?;
        Ok(CommentAnswer::read_some(&response, posted(&response)))
    }

    pub async fn edit_comment(
        &self,
        who: &Identity,
        action: &EditAction,
        comment: &str,
    ) -> Result<CommentAnswer<Option<EditedComment>>, EditFailure> {
        let (endpoint, body) = if action.is_reply {
            ("comment/update_comment_reply", json!({"updateReplyParams": action.params, "replyText": comment}))
        } else {
            ("comment/update_comment", json!({"updateCommentParams": action.params, "commentText": comment}))
        };
        let response = self.edit(who, endpoint, body).await?;
        let edited = find(&response["frameworkUpdates"], "commentEntityPayload")
            .map(|comment| EditedComment::read(&comment["properties"]))
            .filter(|edited| !edited.content.text.is_empty());
        Ok(CommentAnswer::read_some(&response, edited))
    }

    pub async fn act_on_comment(&self, who: &Identity, action: &str) -> Result<CommentAnswer, EditFailure> {
        let body = json!({"actions": [action]});
        let response = self.edit(who, "comment/perform_comment_action", body).await?;
        Ok(CommentAnswer::read(&response, true, ()))
    }
}

impl<T> CommentAnswer<T> {
    // `has_proof` counts when YouTube leaves out whether it worked.
    fn read(response: &Value, has_proof: bool, done: T) -> Self {
        let result = find(response, "actionResult")
            .or_else(|| array(&response["actionResults"]).first())
            .unwrap_or(&Value::Null);
        if result["status"].as_str().map_or(has_proof, |status| status == "STATUS_SUCCEEDED") {
            return Self::Done(done);
        }
        let feedback = &result["feedback"];
        let reason = array(feedback).iter().find_map(|line| text(&line["text"])).or_else(|| text(feedback));
        let reason =
            reason.or_else(|| find(response, "notificationActionRenderer").and_then(|it| text(&it["responseText"])));
        Self::Refused(reason.filter(|reason| !reason.trim().is_empty()))
    }

    fn read_some(response: &Value, done: Option<T>) -> CommentAnswer<Option<T>> {
        CommentAnswer::read(response, done.is_some(), done)
    }
}

fn posted(response: &Value) -> Option<Comment> {
    let entities = entities(response);
    if let Some(thread) = find(&response["actions"], "commentThreadRenderer") {
        return Comment::read_thread(thread, &entities);
    }
    let mut view = find(&response["actions"], "commentViewModel")?;
    while !view["commentViewModel"].is_null() {
        view = &view["commentViewModel"];
    }
    Comment::read(view, &entities)
}

fn entities(response: &Value) -> Entities<'_> {
    let mutations = array(&response["frameworkUpdates"]["entityBatchUpdate"]["mutations"]);
    mutations.iter().filter_map(|entity| Some((entity["entityKey"].as_str()?, &entity["payload"]))).collect()
}

impl Comments {
    fn read(response: &Value) -> Self {
        let entities = entities(response);
        let mut comments = Self::default();
        let commands = array(&response["onResponseReceivedEndpoints"]).iter().filter_map(|endpoint| {
            [&endpoint["reloadContinuationItemsCommand"], &endpoint["appendContinuationItemsAction"]]
                .into_iter()
                .find(|command| !command.is_null())
        });
        for command in commands {
            let items = array(&command["continuationItems"]);
            if let Some(header) = items.iter().map(|item| &item["commentsHeaderRenderer"]).find(|item| !item.is_null())
            {
                comments.count = text(&header["countText"]);
                comments.orders = find(header, "sortFilterSubMenuRenderer").map(orders).unwrap_or_default();
                comments.comment_box = find(&header["createRenderer"], "commentSimpleboxRenderer")
                    .map(|renderer| CommentBox { emojis: EmojiSet::read(header), ..CommentBox::read(renderer) });
            }
            let page = Replies::read(items, &entities);
            comments.threads.extend(page.threads);
            comments.next = page.next.or(comments.next);
        }
        comments
    }
}

impl CommentBox {
    fn read(renderer: &Value) -> Self {
        Self {
            avatar: image(&renderer["authorThumbnail"], AVATAR_WIDTH),
            params: string(&renderer["submitButton"], "createCommentParams"),
            emojis: EmojiSet::default(),
        }
    }
}

impl Replies {
    // Replies are threads of their own, or only comments in the site's older layout.
    fn read(items: &[Value], entities: &Entities) -> Self {
        let mut replies = Self::default();
        for item in items {
            let (thread, comment) = (&item["commentThreadRenderer"], &item["commentViewModel"]);
            if !thread.is_null() {
                replies.threads.extend(Comment::read_thread(thread, entities));
            } else if !comment.is_null() {
                replies.threads.extend(Comment::read(comment, entities));
            } else if let Some(token) = string(&item["continuationItemRenderer"], "token") {
                replies.next = Some(token);
            }
        }
        replies
    }
}

impl Comment {
    fn drop_labels(&mut self) {
        self.replies_label = None;
        self.replies.iter_mut().flat_map(|replies| &mut replies.threads).for_each(Self::drop_labels);
    }

    fn read_thread(thread: &Value, entities: &Entities) -> Option<Self> {
        let mut comment = Self::read(&thread["commentViewModel"]["commentViewModel"], entities)?;
        if comment.highlighted.is_none() && thread["renderingPriority"] == "RENDERING_PRIORITY_LINKED_COMMENT" {
            // The link can also lead to one of its replies, which says so itself then.
            let is_reply = find(&thread["replies"], "linkedCommentText").is_some();
            comment.highlighted = (!is_reply).then(|| HIGHLIGHTED.to_owned());
        }
        let renderer = &thread["replies"]["commentRepliesRenderer"];
        let replies = [&renderer["subThreads"], &renderer["contents"]]
            .into_iter()
            .map(|items| Replies::read(array(items), entities))
            .find(|replies| !replies.threads.is_empty() || replies.next.is_some());
        let label = text(&renderer["viewReplies"]["buttonRenderer"]["text"]);
        // Some have no number, and Arabic ones begin with a mark that nothing ends.
        let label = label.map(|label| label.replace('\u{202b}', "")).filter(|label| label.contains(char::is_numeric));
        Some(Self { replies, replies_label: label, ..comment })
    }

    fn read(view: &Value, entities: &Entities) -> Option<Self> {
        let entity = |key: &str, kind: &str| Some(&entities.get(view[key].as_str()?)?[kind]);
        let comment = entity("commentKey", "commentEntityPayload")?;
        let state = entity("toolbarStateKey", "engagementToolbarStateEntityPayload").unwrap_or(&Value::Null);
        let surface = entity("toolbarSurfaceKey", "engagementToolbarSurfaceEntityPayload").unwrap_or(&Value::Null);
        let chip = entity("commentSurfaceKey", "commentSurfaceEntityPayload").map(|surface| &surface["pdgCommentChip"]);
        let shared = entity("sharedKey", "commentSharedEntityPayload").map(|shared| &shared["strings"]);
        let (properties, author, toolbar) = (&comment["properties"], &comment["author"], &comment["toolbar"]);
        let is = |field: &str| author[field].as_bool().unwrap_or(false);
        // A lone space when nobody liked it.
        let likes = |field: &str| text(&toolbar[field]).filter(|likes| !likes.trim().is_empty());
        let is_hearted = state["heartState"] == "TOOLBAR_HEART_STATE_HEARTED";
        let content = RichText::read(&properties["content"]);
        Some(Self {
            id: properties["commentId"].as_str()?.to_owned(),
            author: author["displayName"].as_str().unwrap_or_default().to_owned(),
            channel_id: author["channelId"].as_str().map(str::to_owned),
            avatar: author["avatarThumbnailUrl"].as_str().map(str::to_owned),
            is_uploader: is("isCreator"),
            is_verified: is("isVerified") || is("isArtist"),
            member: MemberBadge::of_comment(author),
            pinned: text(&view["pinnedText"]),
            highlighted: text(&view["linkedCommentText"]).filter(|label| !label.is_empty()),
            thanks: chip.and_then(SuperThanks::read),
            heart: is_hearted.then(|| Heart {
                avatar: toolbar["creatorThumbnailUrl"].as_str().map(str::to_owned),
                label: text(&toolbar["heartActiveTooltip"]),
            }),
            published: text(&properties["publishedTime"]),
            translate: TranslateOffer::of_comment(comment, &content, shared.unwrap_or(&Value::Null)),
            content,
            rating: match state["likeState"].as_str() {
                Some("TOOLBAR_LIKE_STATE_LIKED") => LikeStatus::Liked,
                Some("TOOLBAR_LIKE_STATE_DISLIKED") => LikeStatus::Disliked,
                _ => LikeStatus::None,
            },
            likes: likes("likeCountNotliked"),
            likes_with_yours: likes("likeCountLiked"),
            reply_count: toolbar["replyCount"].as_str().and_then(count).unwrap_or(0),
            replies_label: None,
            replies: None,
            actions: CommentActions::read(surface, is("isCurrentUser")),
        })
    }
}

impl SuperThanks {
    fn read(chip: &Value) -> Option<Self> {
        let chip = if chip["pdgCommentChipRenderer"].is_object() { &chip["pdgCommentChipRenderer"] } else { chip };
        let colors = &chip["chipColorPalette"];
        let color = |name: &str| colors[name].as_u64().and_then(|color| u32::try_from(color).ok());
        Some(Self {
            amount: text(&chip["chipText"]).filter(|amount| !amount.trim().is_empty())?,
            color: color("backgroundColor"),
            text_color: color("foregroundTitleColor"),
        })
    }
}

impl CommentActions {
    fn read(surface: &Value, is_yours: bool) -> Self {
        let action = |command: &str| string(&surface[command], "action");
        let entries = find(&surface["menuCommand"], "menuRenderer").map_or(&[][..], |menu| array(&menu["items"]));
        Self {
            like: action("likeCommand"),
            unlike: action("unlikeCommand"),
            dislike: action("dislikeCommand"),
            undislike: action("undislikeCommand"),
            reply: string(&surface["replyCommand"], "createReplyParams")
                .map(|params| ReplyAction { params, text: editable_text(&surface["replyCommand"]) }),
            edit: entries.iter().find_map(EditAction::read).filter(|_| is_yours),
            delete: entries.iter().find_map(DeleteAction::read).filter(|_| is_yours),
            report: ReportForm::read(&surface["menuCommand"]).filter(|_| !is_yours),
        }
    }
}

impl EditedComment {
    fn read(properties: &Value) -> Self {
        Self { content: RichText::read(&properties["content"]), published: text(&properties["publishedTime"]) }
    }
}

impl EditAction {
    fn read(entry: &Value) -> Option<Self> {
        let reply = string(entry, "updateReplyParams");
        let is_reply = reply.is_some();
        let params = reply.or_else(|| string(entry, "updateCommentParams"))?;
        Some(Self { params, is_reply, text: editable_text(entry) })
    }
}

impl DeleteAction {
    fn read(entry: &Value) -> Option<Self> {
        if find(entry, "iconType")? != "DELETE" {
            return None;
        }
        let dialog = find(entry, "confirmDialogRenderer").unwrap_or(&Value::Null);
        Some(Self {
            action: find(entry, "performCommentActionEndpoint")?["action"].as_str()?.to_owned(),
            title: text(&dialog["title"]),
            message: array(&dialog["dialogMessages"]).iter().find_map(text),
        })
    }
}

fn editable_text(command: &Value) -> Option<String> {
    find(command, "editableText").and_then(text).filter(|text| !text.is_empty())
}

fn string(value: &Value, key: &str) -> Option<String> {
    find(value, key)?.as_str().map(str::to_owned)
}

fn orders(menu: &Value) -> Vec<Order> {
    let read = |item: &Value| {
        Some(Order {
            name: text(&item["title"])?,
            description: text(&item["subtitle"]),
            token: string(&item["serviceEndpoint"], "token")?,
            is_current: item["selected"].as_bool().unwrap_or(false),
        })
    };
    array(&menu["subMenuItems"]).iter().filter_map(read).collect()
}

// Reads "now", "5 seconds ago" or "2 minutes ago".
fn is_just_now(age: &str) -> bool {
    let mut words = age.split(' ');
    match (words.next(), words.next()) {
        (Some("1" | "2"), Some("minute" | "minutes")) => true,
        (_, Some(unit)) if unit.starts_with("second") => true,
        _ => age.contains("now"),
    }
}

// Large counts are shortened, like "1.2K". Other languages have words for that, which aren't read. Without
// one, a dot, a comma or a space only groups the digits.
fn count(text: &str) -> Option<u32> {
    if let Some(thousands) = text.strip_suffix('K') {
        return Some((thousands.parse::<f64>().ok()? * 1000.0).round() as u32);
    }
    let is_grouping = |letter: char| matches!(letter, '.' | ',' | '\'' | '’') || letter.is_whitespace();
    let digits: String = text.chars().filter(|letter| !is_grouping(*letter)).map(plain_digit).collect();
    digits.parse().ok()
}

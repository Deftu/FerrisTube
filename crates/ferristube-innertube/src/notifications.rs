use anyhow::{Context, Result};
use base64::Engine;
use base64::engine::general_purpose::URL_SAFE;
use ferristube_account::Identity;
use serde_json::{Value, json};
use url::Url;

use crate::api::YouTube;
use crate::config::Config;
use crate::edit::EditFailure;
use crate::json::{array, find, find_all, image, number, text};
use crate::menu::menu_items;
use crate::rich_text::{Target, target};

const LIST: &str = "notification/get_notification_menu";
const INBOX: &str = "NOTIFICATIONS_MENU_REQUEST_TYPE_INBOX";
const AVATAR_WIDTH: u64 = 88;
const PICTURE_WIDTH: u64 = 168;
const MAX_COMMENT_ID: usize = 120;

#[derive(Clone, Debug, Default)]
pub struct Notifications {
    pub sections: Vec<NotificationSection>,
    // For `YouTube::more_notifications`.
    pub next: Option<String>,
    // What YouTube says when there are none.
    pub message: Option<String>,
}

#[derive(Clone, Debug, Default)]
pub struct NotificationSection {
    pub title: Option<String>,
    pub items: Vec<Notification>,
}

#[derive(Clone, Debug)]
pub struct Notification {
    pub id: String,
    pub text: String,
    pub time: Option<String>,
    pub avatar: Option<String>,
    pub picture: Option<String>,
    pub is_read: bool,
    pub target: Option<Target>,
    // Opens the video's page with the comment on top.
    pub comment_params: Option<String>,
    // Tells YouTube that it was opened.
    pub opened: Option<NotificationCommand>,
    pub hide: Option<NotificationChoice>,
    pub opt_out: Option<NotificationChoice>,
}

#[derive(Clone, Debug)]
pub struct NotificationChoice {
    pub label: String,
    pub command: NotificationCommand,
    // What to say once it's done.
    pub done: Option<String>,
}

// Only works for the account that got it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NotificationCommand {
    Interact(String),
    OptOut(String),
}

impl YouTube {
    pub async fn unseen_notifications(&self, who: &Identity) -> Result<u32> {
        let response = self.read_notifications(who, "notification/get_unseen_count", json!({})).await?;
        let count = find(&response, "unseenCount").and_then(number).context("YouTube didn't send a count")?;
        Ok(count.clamp(0.0, f64::from(u32::MAX)) as u32)
    }

    // YouTube takes the new ones for seen from then on.
    pub async fn notifications(&self, who: &Identity) -> Result<Notifications> {
        let body = json!({"notificationsMenuRequestType": INBOX});
        let response = self.read_notifications(who, LIST, body).await.context("loading your notifications")?;
        Ok(Notifications::read(&response))
    }

    // `token` comes from `Notifications::next`.
    pub async fn more_notifications(&self, who: &Identity, token: &str) -> Result<Notifications> {
        let body = json!({"notificationsMenuRequestType": INBOX, "ctoken": token});
        let response = self.read_notifications(who, LIST, body).await.context("loading more notifications")?;
        Ok(Notifications::read_more(&response))
    }

    async fn read_notifications(&self, who: &Identity, endpoint: &str, body: Value) -> Result<Value> {
        // They are for reading, so they're in the person's own language.
        let language = self.config().await?.language.clone();
        let config = Config { language, ..self.config_of(who).await? };
        self.web_as(&config, endpoint, body).await
    }

    pub async fn change_notification(&self, who: &Identity, command: &NotificationCommand) -> Result<(), EditFailure> {
        let (endpoint, body) = match command {
            NotificationCommand::Interact(request) => (
                "notification/record_interactions",
                json!({"serializedRecordNotificationInteractionsRequest": request}),
            ),
            NotificationCommand::OptOut(request) => ("notification/opt_out", json!({"serializedOptOut": request})),
        };
        self.edit(who, endpoint, body).await?;
        Ok(())
    }
}

impl Notifications {
    fn read(response: &Value) -> Self {
        let mut sections = Vec::new();
        find_all(&response["actions"], "multiPageMenuNotificationSectionRenderer", &mut sections);
        let mut this = Self::default();
        for section in sections {
            let title = text(&section["notificationSectionTitle"]);
            this.add(title, &section["items"]);
        }
        this
    }

    fn read_more(response: &Value) -> Self {
        let mut added = Vec::new();
        find_all(response, "continuationItems", &mut added);
        if added.is_empty() {
            return Self::read(response);
        }
        let mut this = Self::default();
        added.into_iter().for_each(|items| this.add(None, items));
        this
    }

    fn add(&mut self, title: Option<String>, items: &Value) {
        let mut section = NotificationSection { title, items: Vec::new() };
        for item in array(items) {
            if let Some(notification) = item.get("notificationRenderer") {
                section.items.extend(Notification::read(notification));
            } else if let Some(more) = item.get("continuationItemRenderer") {
                let endpoint = &more["continuationEndpoint"];
                self.next = find(endpoint, "ctoken").or_else(|| find(endpoint, "token")).and_then(text);
            } else if let Some(message) = item.get("messageRenderer") {
                self.message = text(&message["text"]).or(self.message.take());
            }
        }
        if !section.items.is_empty() {
            self.sections.push(section);
        }
    }
}

impl Notification {
    fn read(item: &Value) -> Option<Self> {
        let command = &item["navigationEndpoint"];
        let inbox = &command["getCommentsFromInboxCommand"];
        let video = inbox["videoId"].as_str();
        let target = match video {
            Some(id) => Some(Target::Video { video_id: id.to_owned(), start: 0.0 }),
            None => target(command, ""),
        };
        let comment = text(&inbox["linkedCommentId"]).or_else(|| linked_comment(command));
        let menu = menu_items(&item["contextualMenu"]);
        Some(Self {
            id: text(&item["notificationId"])?,
            text: text(&item["shortMessage"])?,
            time: text(&item["sentTimeText"]),
            avatar: image(&item["thumbnail"], AVATAR_WIDTH),
            picture: image(&item["videoThumbnail"], PICTURE_WIDTH),
            is_read: item["read"] == true,
            comment_params: text(&command["watchEndpoint"]["params"])
                .or_else(|| comment.as_deref().and_then(comment_params)),
            target,
            opened: interaction(&item["recordClickEndpoint"]),
            hide: menu.iter().find_map(|entry| {
                let endpoint = find(entry.command, "recordNotificationInteractionsEndpoint")?;
                find(&endpoint["actions"], "hideEnclosingAction")?;
                Some(NotificationChoice {
                    label: entry.label.clone(),
                    command: interaction(entry.command)?,
                    done: None,
                })
            }),
            opt_out: menu.iter().find_map(|entry| {
                let endpoint = find(entry.command, "notificationOptOutEndpoint")?;
                Some(NotificationChoice {
                    label: entry.label.clone(),
                    command: NotificationCommand::OptOut(text(&endpoint["serializedOptOut"])?),
                    done: text(&endpoint["optOutText"]),
                })
            }),
        })
    }
}

fn interaction(command: &Value) -> Option<NotificationCommand> {
    find(command, "serializedInteractionsRequest").and_then(text).map(NotificationCommand::Interact)
}

fn linked_comment(command: &Value) -> Option<String> {
    let address = command["commandMetadata"]["webCommandMetadata"]["url"].as_str()?;
    let url = Url::parse("https://www.youtube.com").ok()?.join(address).ok()?;
    url.query_pairs().find(|(name, _)| name == "lc").map(|(_, id)| id.into_owned())
}

// For `YouTube::watch_page`, to have that comment on top. The same as in the link that every comment has on its date.
pub fn comment_params(id: &str) -> Option<String> {
    let length = u8::try_from(id.len()).ok().filter(|&length| length > 0 && id.len() <= MAX_COMMENT_ID)?;
    let mut message = vec![0x7a, length];
    message.extend_from_slice(id.as_bytes());
    message.extend_from_slice(&[0xa2, 0x02, 0x03, 0xc0, 0x01, 0x00]);
    Some(URL_SAFE.encode(message).replace('=', "%3D"))
}

use std::sync::Arc;

use serde_json::Value;

use crate::json::{number, text};
use crate::live_chat::item::{ChatItem, ChatText};
use crate::live_chat::poll::ChatPoll;

#[derive(Clone, Debug)]
pub enum ChatEvent {
    // Everything before this is out of date.
    Cleared,
    Added(Box<ChatItem>),
    // Without an item, the old one only goes away.
    Replaced { id: Arc<str>, item: Option<Box<ChatItem>> },
    // The message stays, with this text in its place.
    Deleted { id: Arc<str>, notice: Option<String> },
    AuthorDeleted { channel_id: Arc<str>, notice: Option<String> },
    Removed { id: Arc<str> },
    AuthorRemoved { channel_id: Arc<str> },
    Pinned(Box<ChatPin>),
    Unpinned { id: Arc<str> },
    // A Super Chat or a new member, above the chat for a while.
    Ticker(Box<ChatTicker>),
    Poll(ChatPoll),
    PollClosed,
    // The connection is gone, in YouTube's words.
    Reconnecting(String),
}

#[derive(Clone, Debug)]
pub struct ChatPin {
    pub id: Arc<str>,
    // Reads like "Pinned by Some Channel".
    pub headline: Option<ChatText>,
    pub item: ChatItem,
}

#[derive(Clone, Debug)]
pub struct ChatTicker {
    pub item: ChatItem,
    // Reads like "$5.00" or "Member".
    pub label: Option<String>,
    // How long it stays, and how long it stays in all, in seconds.
    pub left: f64,
    pub length: f64,
    // As 0xAARRGGBB.
    pub color: u32,
    pub end_color: u32,
    pub text_color: u32,
}

impl ChatEvent {
    // Nothing for what doesn't change the chat.
    pub(super) fn read(action: &Value) -> Option<Self> {
        let (name, action) = action.as_object()?.iter().find(|(name, _)| *name != "clickTrackingParams")?;
        let id = |key: &str| action[key].as_str().map(Arc::from);
        let notice = || text(&action["deletedStateMessage"]);
        Some(match name.as_str() {
            "addChatItemAction" => {
                let item = ChatItem::read(&action["item"])?;
                Self::Added(Box::new(ChatItem { client_id: id("clientId"), ..item }))
            }
            "replaceChatItemAction" => Self::Replaced {
                id: id("targetItemId")?,
                item: ChatItem::read(&action["replacementItem"]).map(Box::new),
            },
            "markChatItemAsDeletedAction" => Self::Deleted { id: id("targetItemId")?, notice: notice() },
            "markChatItemsByAuthorAsDeletedAction" => {
                Self::AuthorDeleted { channel_id: id("externalChannelId")?, notice: notice() }
            }
            "removeChatItemAction" => Self::Removed { id: id("targetItemId")? },
            "removeChatItemByAuthorAction" => Self::AuthorRemoved { channel_id: id("externalChannelId")? },
            "addBannerToLiveChatCommand" => Self::banner(&action["bannerRenderer"]["liveChatBannerRenderer"])?,
            "removeBannerForLiveChatCommand" => Self::Unpinned { id: id("targetActionId")? },
            "addLiveChatTickerItemAction" => Self::Ticker(Box::new(ChatTicker::read(action)?)),
            "showLiveChatActionPanelAction" => Self::Poll(ChatPoll::read(&action["panelToShow"])?),
            "updateLiveChatPollAction" => Self::Poll(ChatPoll::read(&action["pollToUpdate"])?),
            "closeLiveChatActionPanelAction" => Self::PollClosed,
            // `LiveChat` takes these apart.
            "replayChatItemAction" => return None,
            _ => {
                log::debug!("unknown chat action {name}");
                return None;
            }
        })
    }

    fn banner(banner: &Value) -> Option<Self> {
        if let Some(poll) = ChatPoll::read(&banner["contents"]) {
            return Some(Self::Poll(poll));
        }
        let headline = &banner["header"]["liveChatBannerHeaderRenderer"]["text"];
        Some(Self::Pinned(Box::new(ChatPin {
            id: banner["actionId"].as_str()?.into(),
            headline: headline.is_object().then(|| ChatText::read(headline)),
            item: ChatItem::read(&banner["contents"])?,
        })))
    }
}

impl ChatTicker {
    fn read(action: &Value) -> Option<Self> {
        let ticker = action["item"].as_object()?.values().next()?;
        let color = |key: &str| ticker[key].as_u64().unwrap_or(0) as u32;
        let left = number(&ticker["durationSec"]).or_else(|| number(&action["durationSec"]))?;
        Some(Self {
            item: ChatItem::read(&ticker["showItemEndpoint"]["showLiveChatItemEndpoint"]["renderer"])?,
            label: text(&ticker["amount"]).or_else(|| text(&ticker["detailText"])),
            left,
            length: number(&ticker["fullDurationSec"]).unwrap_or(left),
            color: color("startBackgroundColor"),
            end_color: color("endBackgroundColor"),
            text_color: if ticker["amountTextColor"].is_null() {
                color("detailTextColor")
            } else {
                color("amountTextColor")
            },
        })
    }
}

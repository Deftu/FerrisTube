use std::sync::Arc;

use serde_json::Value;

use crate::json::{array, image, number, text};
use crate::live_chat::menu::ChatMenuLink;
use crate::rich_text::{Target, target};

const AVATAR_WIDTH: u64 = 64;
const EMOJI_WIDTH: u64 = 48;
const BADGE_WIDTH: u64 = 32;
const STICKER_WIDTH: u64 = 208;
const GIFT_WIDTH: u64 = 160;

#[derive(Clone, Debug)]
pub struct ChatItem {
    pub id: Arc<str>,
    // Nothing for what YouTube itself says.
    pub author: Option<ChatAuthor>,
    // In microseconds since 1970.
    pub sent_at: Option<i64>,
    // Reads like "1:23". Only in a replay.
    pub time: Option<String>,
    pub kind: ChatItemKind,
    // For `YouTube::chat_menu`. Missing where YouTube has no menu.
    pub menu: Option<ChatMenuLink>,
    // What the sender's app called it.
    pub(super) client_id: Option<Arc<str>>,
}

#[derive(Clone, Debug)]
pub enum ChatItemKind {
    Message(ChatText),
    SuperChat {
        amount: String,
        message: ChatText,
        colors: ChatColors,
    },
    SuperSticker {
        amount: String,
        picture: Option<String>,
        // What it shows, for screen readers.
        label: String,
        colors: ChatColors,
    },
    Member {
        // Reads like "Member for 6 months". Only for a milestone.
        milestone: Option<ChatText>,
        // Reads like "Welcome to the club!" or the level's name.
        headline: ChatText,
        message: Option<ChatText>,
    },
    // Someone bought memberships for others.
    GiftPurchase {
        headline: ChatText,
        picture: Option<String>,
    },
    GiftReceived(ChatText),
    // From YouTube: a welcome, slow mode, members only and the like.
    Notice {
        // The name YouTube has for it, like "SLOW_MODE".
        icon: Option<String>,
        text: ChatText,
        detail: Option<ChatText>,
    },
}

// As 0xAARRGGBB.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ChatColors {
    pub header: u32,
    pub header_text: u32,
    pub body: u32,
    pub body_text: u32,
    pub author: u32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ChatAuthor {
    pub name: String,
    pub channel_id: Option<Arc<str>>,
    pub avatar: Option<String>,
    pub badges: Vec<ChatBadge>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ChatBadge {
    pub kind: ChatBadgeKind,
    // Reads like "Moderator" or "Member (6 months)".
    pub label: String,
    // The channel's own picture for its members.
    pub picture: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChatBadgeKind {
    Owner,
    Moderator,
    Verified,
    Member,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ChatText {
    pub parts: Vec<ChatPart>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum ChatPart {
    Text { text: String, is_bold: bool, is_italic: bool, link: Option<Target> },
    Emoji(ChatEmoji),
}

#[derive(Clone, Debug, PartialEq)]
pub struct ChatEmoji {
    // The emoji itself if it's a standard one.
    pub id: String,
    // Reads like ":smile:".
    pub shortcuts: Vec<String>,
    pub picture: Option<String>,
    // The channel's or YouTube's own.
    pub is_custom: bool,
    // A member's emoji that this person can't use.
    pub is_locked: bool,
}

impl ChatItem {
    // Nothing for a placeholder, and for what this app doesn't know.
    pub(super) fn read(item: &Value) -> Option<Self> {
        let (name, item) = item.as_object()?.iter().find(|(name, _)| name.ends_with("Renderer"))?;
        let mut author = ChatAuthor::read(item);
        let kind = match name.as_str() {
            "liveChatTextMessageRenderer" => ChatItemKind::Message(ChatText::read(&item["message"])),
            "liveChatPaidMessageRenderer" => ChatItemKind::SuperChat {
                amount: text(&item["purchaseAmountText"])?,
                message: ChatText::read(&item["message"]),
                colors: ChatColors::of_message(item),
            },
            "liveChatPaidStickerRenderer" => ChatItemKind::SuperSticker {
                amount: text(&item["purchaseAmountText"])?,
                picture: image(&item["sticker"], STICKER_WIDTH),
                label: label(&item["sticker"]),
                colors: ChatColors::of_sticker(item),
            },
            "liveChatMembershipItemRenderer" => ChatItemKind::Member {
                milestone: ChatText::read_some(&item["headerPrimaryText"]),
                headline: ChatText::read(&item["headerSubtext"]),
                message: ChatText::read_some(&item["message"]),
            },
            "liveChatSponsorshipsGiftPurchaseAnnouncementRenderer" => {
                let header = &item["header"]["liveChatSponsorshipsHeaderRenderer"];
                author = ChatAuthor::read(header).map(|author| ChatAuthor { channel_id: channel(item), ..author });
                ChatItemKind::GiftPurchase {
                    headline: ChatText::read(&header["primaryText"]),
                    picture: image(&header["image"], GIFT_WIDTH),
                }
            }
            "liveChatSponsorshipsGiftRedemptionAnnouncementRenderer" => {
                ChatItemKind::GiftReceived(ChatText::read(&item["message"]))
            }
            "liveChatViewerEngagementMessageRenderer" => notice(item, &item["message"], &Value::Null),
            "liveChatModeChangeMessageRenderer" | "liveChatDonationAnnouncementRenderer" => {
                notice(item, &item["text"], &item["subtext"])
            }
            "liveChatPlaceholderItemRenderer" => return None,
            _ => {
                log::debug!("unknown chat item {name}");
                return None;
            }
        };
        Some(Self {
            id: item["id"].as_str()?.into(),
            author,
            sent_at: number(&item["timestampUsec"]).map(|time| time as i64),
            time: text(&item["timestampText"]),
            kind,
            menu: ChatMenuLink::read(item),
            client_id: None,
        })
    }
}

fn notice(item: &Value, text: &Value, detail: &Value) -> ChatItemKind {
    ChatItemKind::Notice {
        icon: item["icon"]["iconType"].as_str().map(str::to_owned),
        text: ChatText::read(text),
        detail: ChatText::read_some(detail),
    }
}

fn label(value: &Value) -> String {
    value["accessibility"]["accessibilityData"]["label"].as_str().unwrap_or_default().to_owned()
}

fn channel(item: &Value) -> Option<Arc<str>> {
    item["authorExternalChannelId"].as_str().map(Arc::from)
}

impl ChatAuthor {
    pub(super) fn read(item: &Value) -> Option<Self> {
        Some(Self {
            name: text(&item["authorName"])?,
            channel_id: channel(item),
            avatar: image(&item["authorPhoto"], AVATAR_WIDTH),
            badges: array(&item["authorBadges"]).iter().filter_map(ChatBadge::read).collect(),
        })
    }

    pub fn has(&self, kind: ChatBadgeKind) -> bool {
        self.badges.iter().any(|badge| badge.kind == kind)
    }
}

impl ChatBadge {
    fn read(badge: &Value) -> Option<Self> {
        let badge = &badge["liveChatAuthorBadgeRenderer"];
        let kind = match badge["icon"]["iconType"].as_str() {
            Some("OWNER") => ChatBadgeKind::Owner,
            Some("MODERATOR") => ChatBadgeKind::Moderator,
            Some("VERIFIED") => ChatBadgeKind::Verified,
            _ if badge["customThumbnail"].is_object() => ChatBadgeKind::Member,
            _ => return None,
        };
        let label = badge["tooltip"].as_str().map_or_else(|| label(badge), str::to_owned);
        Some(Self { kind, label, picture: image(&badge["customThumbnail"], BADGE_WIDTH) })
    }
}

impl ChatColors {
    fn of_message(item: &Value) -> Self {
        let color = |key: &str| item[key].as_u64().unwrap_or(0) as u32;
        Self {
            header: color("headerBackgroundColor"),
            header_text: color("headerTextColor"),
            body: color("bodyBackgroundColor"),
            body_text: color("bodyTextColor"),
            author: color("authorNameTextColor"),
        }
    }

    fn of_sticker(item: &Value) -> Self {
        let color = |key: &str| item[key].as_u64().unwrap_or(0) as u32;
        Self {
            header: color("moneyChipBackgroundColor"),
            header_text: color("moneyChipTextColor"),
            body: color("backgroundColor"),
            body_text: color("moneyChipTextColor"),
            author: color("authorNameTextColor"),
        }
    }
}

impl ChatText {
    pub(super) fn read(value: &Value) -> Self {
        let Some(runs) = value["runs"].as_array() else {
            let text = text(value).filter(|text| !text.is_empty());
            let part = text.map(|text| ChatPart::Text { text, is_bold: false, is_italic: false, link: None });
            return Self { parts: part.into_iter().collect() };
        };
        let parts = runs.iter().filter_map(|run| {
            if run["emoji"].is_object() {
                return ChatEmoji::read(&run["emoji"]).map(ChatPart::Emoji);
            }
            let text = run["text"].as_str().filter(|text| !text.is_empty())?;
            Some(ChatPart::Text {
                text: text.to_owned(),
                is_bold: run["bold"] == true,
                is_italic: run["italics"] == true,
                link: target(&run["navigationEndpoint"], text),
            })
        });
        Self { parts: parts.collect() }
    }

    fn read_some(value: &Value) -> Option<Self> {
        Some(Self::read(value)).filter(|text| !text.parts.is_empty())
    }

    // Without pictures, for a tooltip or the clipboard.
    pub fn plain(&self) -> String {
        let parts = self.parts.iter().map(|part| match part {
            ChatPart::Text { text, .. } => text.as_str(),
            ChatPart::Emoji(emoji) if emoji.is_custom => emoji.shortcuts.first().map_or("", String::as_str),
            ChatPart::Emoji(emoji) => &emoji.id,
        });
        parts.collect()
    }
}

impl ChatEmoji {
    pub(super) fn read(emoji: &Value) -> Option<Self> {
        Some(Self {
            id: emoji["emojiId"].as_str()?.to_owned(),
            shortcuts: array(&emoji["shortcuts"]).iter().filter_map(|it| it.as_str().map(str::to_owned)).collect(),
            picture: image(&emoji["image"], EMOJI_WIDTH),
            is_custom: emoji["isCustomEmoji"] == true,
            is_locked: emoji["isLocked"] == true,
        })
    }
}

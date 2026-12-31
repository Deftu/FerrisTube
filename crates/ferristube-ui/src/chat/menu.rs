use ferristube_innertube::{ChatItem, ChatItemKind};

use crate::icons::Icon;

// `name` is the one that YouTube has for it.
pub fn menu_icon(name: &str) -> Icon {
    match name {
        "FLAG" => Icon::ReportHistory,
        "BLOCK_USER" => Icon::NotInterested,
        "DELETE" => Icon::Delete,
        "KEEP" | "KEEP_OFF" => Icon::Pin,
        "HOURGLASS" => Icon::SleepTimer,
        "REMOVE_CIRCLE" | "ADD_CIRCLE" => Icon::VisibilityOff,
        "ADD_MODERATOR" | "REMOVE_MODERATOR" => Icon::Moderator,
        _ => Icon::MoreHorizontal,
    }
}

// What someone wrote, without the rest of a card.
pub fn words(item: &ChatItem) -> Option<String> {
    let text = match &item.kind {
        ChatItemKind::Message(text) | ChatItemKind::SuperChat { message: text, .. } => text,
        ChatItemKind::Member { message, .. } => message.as_ref()?,
        _ => return None,
    };
    Some(text.plain()).filter(|text| !text.trim().is_empty())
}

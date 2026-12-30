use std::rc::Rc;
use std::sync::Arc;

use ferristube_innertube::{ChatAuthor, ChatItem, ChatItemKind, ChatPart, ChatText};
use gpui::App;
use jiff::Timestamp;
use jiff::tz::TimeZone;

use crate::streamer::{Me, Streamer, YOU};
use crate::theme::Theme;

// What a message is drawn with.
#[derive(Clone)]
pub struct Paint {
    pub theme: Theme,
    // Whether a live chat says when each message came.
    has_times: bool,
    // Who has to stay unknown.
    me: Option<Rc<Me>>,
}

impl Paint {
    pub fn now(cx: &App) -> Self {
        Self { has_times: false, theme: cx.global::<Theme>().clone(), me: cx.global::<Streamer>().hidden().cloned() }
    }

    pub fn with_times(self, has_times: bool) -> Self {
        Self { has_times, ..self }
    }

    // The message as it may be seen.
    pub fn disguise(&self, item: &Arc<ChatItem>) -> Arc<ChatItem> {
        let Some(me) = &self.me else { return item.clone() };
        let author = item.author.as_ref().filter(|author| is_by(author, me));
        let kind = disguised_kind(&item.kind, me);
        if author.is_none() && kind.is_none() {
            return item.clone();
        }
        let mut shown = ChatItem::clone(item);
        if let Some(author) = &mut shown.author
            && is_by(author, me)
        {
            author.name = YOU.into();
            author.avatar = None;
        }
        shown.kind = kind.unwrap_or(shown.kind);
        Arc::new(shown)
    }

    pub fn disguise_author(&self, author: &ChatAuthor) -> ChatAuthor {
        let mut author = author.clone();
        if self.me.as_ref().is_some_and(|me| is_by(&author, me)) {
            author.name = YOU.into();
            author.avatar = None;
        }
        author
    }

    // Reads like "8:04 PM".
    pub fn time_of(&self, item: &ChatItem) -> Option<String> {
        let sent = Timestamp::from_microsecond(item.sent_at.filter(|_| self.has_times)?).ok()?;
        Some(sent.to_zoned_datetime(TimeZone::system()).strftime("%-I:%M %p").to_string())
    }

    pub fn disguise_text(&self, text: &ChatText) -> Option<ChatText> {
        disguised(text, self.me.as_deref()?)
    }
}

fn is_by(author: &ChatAuthor, me: &Me) -> bool {
    author.channel_id.as_deref().is_some_and(|id| me.has_channel(id)) || me.has_name(&author.name)
}

fn disguised_kind(kind: &ChatItemKind, me: &Me) -> Option<ChatItemKind> {
    let mut shown = kind.clone();
    let mut is_new = false;
    let mut replace = |text: &mut ChatText| {
        if let Some(new) = disguised(text, me) {
            *text = new;
            is_new = true;
        }
    };
    match &mut shown {
        ChatItemKind::Message(message)
        | ChatItemKind::GiftReceived(message)
        | ChatItemKind::SuperChat { message, .. }
        | ChatItemKind::GiftPurchase { headline: message, .. } => replace(message),
        ChatItemKind::Member { milestone, headline, message } => {
            replace(headline);
            milestone.iter_mut().chain(message).for_each(replace);
        }
        ChatItemKind::Notice { text, detail, .. } => {
            replace(text);
            detail.iter_mut().for_each(replace);
        }
        ChatItemKind::SuperSticker { .. } => {}
    }
    is_new.then_some(shown)
}

fn disguised(text: &ChatText, me: &Me) -> Option<ChatText> {
    let is_named = |part: &ChatPart| matches!(part, ChatPart::Text { text, .. } if me.is_in(text));
    if !text.parts.iter().any(is_named) {
        return None;
    }
    let mut shown = text.clone();
    for part in &mut shown.parts {
        if let ChatPart::Text { text, .. } = part
            && let Some(new) = me.leave_out(text)
        {
            *text = new;
        }
    }
    Some(shown)
}

use std::rc::Rc;
use std::sync::Arc;

use ferristube_innertube::{ChatAuthor, ChatItem, ChatItemKind, ChatPart, ChatText};
use jiff::Timestamp;
use jiff::tz::TimeZone;

use crate::theme::Theme;

// Whoever has to stay unknown, for an app that can keep them so.
pub trait Disguise {
    // What they are called instead.
    fn name(&self) -> &str;
    fn is_by(&self, author: &ChatAuthor) -> bool;
    // Nothing if the text doesn't name them.
    fn leave_out(&self, text: &str) -> Option<String>;
}

// What a message is drawn with.
#[derive(Clone)]
pub struct Paint {
    pub theme: Theme,
    // Whether a live chat says when each message came.
    has_times: bool,
    disguise: Option<Rc<dyn Disguise>>,
}

impl Paint {
    pub fn new(theme: Theme, disguise: Option<Rc<dyn Disguise>>) -> Self {
        Self { theme, has_times: false, disguise }
    }

    pub fn with_times(self, has_times: bool) -> Self {
        Self { has_times, ..self }
    }

    // The message as it may be seen.
    pub fn disguise(&self, item: &Arc<ChatItem>) -> Arc<ChatItem> {
        let Some(me) = self.disguise.as_deref() else { return item.clone() };
        let author = item.author.as_ref().filter(|author| me.is_by(author));
        let kind = disguised_kind(&item.kind, me);
        if author.is_none() && kind.is_none() {
            return item.clone();
        }
        let mut shown = ChatItem::clone(item);
        if let Some(author) = &mut shown.author
            && me.is_by(author)
        {
            author.name = me.name().to_owned();
            author.avatar = None;
        }
        shown.kind = kind.unwrap_or(shown.kind);
        Arc::new(shown)
    }

    pub fn disguise_author(&self, author: &ChatAuthor) -> ChatAuthor {
        let mut author = author.clone();
        if let Some(me) = self.disguise.as_deref().filter(|me| me.is_by(&author)) {
            author.name = me.name().to_owned();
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
        disguised(text, self.disguise.as_deref()?)
    }
}

fn disguised_kind(kind: &ChatItemKind, me: &dyn Disguise) -> Option<ChatItemKind> {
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

fn disguised(text: &ChatText, me: &dyn Disguise) -> Option<ChatText> {
    let mut shown = None;
    for (index, part) in text.parts.iter().enumerate() {
        if let ChatPart::Text { text: old, .. } = part
            && let Some(new) = me.leave_out(old)
            && let Some(ChatPart::Text { text: old, .. }) =
                shown.get_or_insert_with(|| text.clone()).parts.get_mut(index)
        {
            *old = new;
        }
    }
    shown
}

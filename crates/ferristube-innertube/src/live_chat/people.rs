use serde_json::Value;

use crate::json::{array, text};
use crate::live_chat::item::ChatAuthor;

// Some of those who take part, as YouTube picks them.
#[derive(Clone, Debug)]
pub struct ChatPeople {
    // Reads like "Participants".
    pub title: Option<String>,
    pub people: Vec<ChatAuthor>,
}

impl ChatPeople {
    pub(super) fn read(list: &Value) -> Option<Self> {
        let list = &list["liveChatParticipantsListRenderer"];
        let people = array(&list["participants"]).iter();
        let people: Vec<_> =
            people.filter_map(|person| ChatAuthor::read(&person["liveChatParticipantRenderer"])).collect();
        (!people.is_empty()).then(|| Self { title: text(&list["title"]), people })
    }
}

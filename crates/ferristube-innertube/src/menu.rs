use serde_json::Value;

use crate::json::{find, find_all, text};

// An entry of a ⋮ menu, with what the website does when it's chosen.
pub struct MenuItem<'a> {
    pub label: String,
    pub icon: &'a str,
    pub command: &'a Value,
}

pub fn menu_items(menu: &Value) -> Vec<MenuItem<'_>> {
    let mut items = Vec::new();
    for name in ["menuServiceItemRenderer", "menuNavigationItemRenderer", "listItemViewModel"] {
        let mut found = Vec::new();
        find_all(menu, name, &mut found);
        items.extend(found.into_iter().filter_map(MenuItem::read));
    }
    items
}

impl<'a> MenuItem<'a> {
    fn read(item: &'a Value) -> Option<Self> {
        let commands = [
            &item["serviceEndpoint"],
            &item["navigationEndpoint"],
            &item["rendererContext"]["commandContext"]["onTap"],
        ];
        let icon = item["icon"]["iconType"].as_str().or_else(|| find(&item["leadingImage"], "imageName")?.as_str());
        Some(Self {
            label: text(&item["text"]).or_else(|| text(&item["title"]))?,
            icon: icon.unwrap_or_default(),
            command: commands.into_iter().find(|command| command.is_object())?,
        })
    }
}

// What the website asks before it does something.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Question {
    pub title: String,
    pub lines: Vec<String>,
    pub answer: String,
}

impl Question {
    pub(crate) fn read(command: &Value) -> Option<Self> {
        let dialog = find(command, "confirmDialogRenderer")?;
        let messages = dialog["dialogMessages"].as_array()?.iter().filter_map(text).collect::<Vec<_>>();
        let mut lines = messages.iter().flat_map(|message| message.split("\n\n")).map(str::to_owned);
        Some(Self {
            // A short question comes without a title.
            title: text(&dialog["title"]).or_else(|| lines.next())?,
            lines: lines.collect(),
            answer: text(&dialog["confirmButton"]["buttonRenderer"]["text"])?,
        })
    }
}

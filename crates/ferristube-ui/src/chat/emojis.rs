use std::sync::Arc;

use ferristube_innertube::{ChatEmoji, EmojiGroup};
use gpui::SharedString;

const STANDARD: &str = "😀 😃 😄 😁 😆 😅 😂 🤣 🙂 😉 😊 😇 🥰 😍 🤩 😘 😋 😜 🤪 🤗 🤭 🤫 🤔 😐 😏 😒 🙄 😬 😌 😴 😷 🤒 \
    🤯 🤠 🥳 😎 🤓 😕 😮 😳 🥺 😢 😭 😱 😤 😡 💀 💩 🤡 👻 👽 🤖 👍 👎 👏 🙌 🤝 🙏 💪 👀 👋 ✌️ 🤞 👌 🤘 👇 👆 \
    ❤️ 🧡 💛 💚 💙 💜 🖤 💔 💯 💥 🔥 ✨ ⭐ 🎉 🎊 🎁 🏆 🎮 🎵 🎤 🎬 🚀 ☕ 🍕 🍿 🐐 🐸 🐶 🐱 ✅ ❌ ❓ ❗";

// What a chat or a comment lets people pick: its own ones first, and then the usual ones.
#[derive(Clone)]
pub struct ChatEmojis {
    pub all: Arc<[EmojiChoice]>,
    // What the text has in place of a picture, like ":smile:".
    pub shortcuts: Arc<[SharedString]>,
}

pub struct EmojiChoice {
    // What goes into the text.
    pub text: SharedString,
    pub picture: Option<SharedString>,
    pub name: SharedString,
    pub is_locked: bool,
}

impl ChatEmojis {
    pub fn new(own: &[ChatEmoji]) -> Self {
        let custom = || own.iter().filter(|emoji| emoji.is_custom);
        let choices = custom().filter_map(|emoji| {
            let name = SharedString::from(emoji.shortcuts.first()?);
            let picture = Some(emoji.picture.clone()?.into());
            Some(EmojiChoice { text: name.clone(), picture, name, is_locked: emoji.is_locked })
        });
        let shortcuts = custom().flat_map(|emoji| &emoji.shortcuts).map(SharedString::from);
        Self::before_usual(choices, shortcuts.collect())
    }

    // Those of the channel and of YouTube. The rest of the groups are on every keyboard.
    pub fn of_comments(groups: &[EmojiGroup]) -> Self {
        let choices = groups.iter().flat_map(|group| &group.emojis).filter_map(|emoji| {
            let name = SharedString::from(&emoji.text);
            let picture = Some(emoji.picture.clone()?.into());
            Some(EmojiChoice { text: name.clone(), picture, name, is_locked: emoji.is_locked })
        });
        Self::before_usual(choices, Arc::default())
    }

    // For a name in a text, like ":smile:".
    pub fn picture(&self, name: &str) -> Option<String> {
        let emoji = self.all.iter().find(|emoji| emoji.text == name)?;
        emoji.picture.as_ref().map(ToString::to_string)
    }

    fn before_usual(own: impl Iterator<Item = EmojiChoice>, shortcuts: Arc<[SharedString]>) -> Self {
        let standard = STANDARD.split_whitespace().map(|emoji| EmojiChoice {
            text: emoji.into(),
            picture: None,
            name: SharedString::default(),
            is_locked: false,
        });
        Self { all: own.chain(standard).collect(), shortcuts }
    }
}

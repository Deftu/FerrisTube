use std::rc::Rc;

use ferristube_innertube::ChatEmoji;
use gpui::prelude::*;
use gpui::{App, Div, ElementId, ObjectFit, SharedString, UniformListScrollHandle, Window, div, img, px, uniform_list};

use crate::theme::Theme;
use crate::tooltip::tooltip;

const CELL: f32 = 40.0;
const PICTURE: f32 = 24.0;
const HEIGHT: f32 = 200.0;
const LOCKED: f32 = 0.35;
const STANDARD: &str = "😀 😃 😄 😁 😆 😅 😂 🤣 🙂 😉 😊 😇 🥰 😍 🤩 😘 😋 😜 🤪 🤗 🤭 🤫 🤔 😐 😏 😒 🙄 😬 😌 😴 😷 🤒 \
    🤯 🤠 🥳 😎 🤓 😕 😮 😳 🥺 😢 😭 😱 😤 😡 💀 💩 🤡 👻 👽 🤖 👍 👎 👏 🙌 🤝 🙏 💪 👀 👋 ✌️ 🤞 👌 🤘 👇 👆 \
    ❤️ 🧡 💛 💚 💙 💜 🖤 💔 💯 💥 🔥 ✨ ⭐ 🎉 🎊 🎁 🏆 🎮 🎵 🎤 🎬 🚀 ☕ 🍕 🍿 🐐 🐸 🐶 🐱 ✅ ❌ ❓ ❗";

// What the chat lets people pick.
pub struct EmojiPicker {
    all: Rc<[Choice]>,
    scroll: UniformListScrollHandle,
}

struct Choice {
    // What goes into the text.
    text: SharedString,
    picture: Option<SharedString>,
    name: SharedString,
    is_locked: bool,
}

pub type OnPick = Rc<dyn Fn(&SharedString, &mut Window, &mut App)>;

impl EmojiPicker {
    pub fn new(own: &[ChatEmoji]) -> Self {
        let own = own.iter().filter(|emoji| emoji.is_custom).filter_map(|emoji| {
            let name = SharedString::from(emoji.shortcuts.first()?);
            let picture = Some(emoji.picture.clone()?.into());
            Some(Choice { text: name.clone(), picture, name, is_locked: emoji.is_locked })
        });
        let standard = STANDARD.split_whitespace().map(|emoji| Choice {
            text: emoji.into(),
            picture: None,
            name: SharedString::default(),
            is_locked: false,
        });
        Self { all: own.chain(standard).collect(), scroll: UniformListScrollHandle::new() }
    }

    pub fn view(&self, width: f32, theme: &Theme, on_pick: OnPick) -> Div {
        let columns = ((width / CELL) as usize).max(1);
        let (all, hover) = (self.all.clone(), theme.chip);
        let rows = uniform_list("emoji-rows", all.len().div_ceil(columns), move |range, _, _| {
            let row = |row: usize| {
                let cells = all.iter().enumerate().skip(row * columns).take(columns).map(|(index, choice)| {
                    let picture = match &choice.picture {
                        Some(picture) => {
                            img(picture.clone()).size(px(PICTURE)).object_fit(ObjectFit::Contain).into_any_element()
                        }
                        None => choice.text.clone().into_any_element(),
                    };
                    let cell = div()
                        .id(ElementId::from(index))
                        .size(px(CELL))
                        .flex()
                        .flex_none()
                        .items_center()
                        .justify_center()
                        .rounded(px(8.0))
                        .child(picture)
                        .when(!choice.name.is_empty(), |cell| {
                            let name = match choice.is_locked {
                                true => format!("{} (members only)", choice.name).into(),
                                false => choice.name.clone(),
                            };
                            cell.tooltip(tooltip(name))
                        });
                    if choice.is_locked {
                        return cell.opacity(LOCKED);
                    }
                    let (on_pick, text) = (on_pick.clone(), choice.text.clone());
                    cell.cursor_pointer()
                        .hover(move |style| style.bg(hover))
                        .on_click(move |_, window, cx| on_pick(&text, window, cx))
                });
                div().flex().children(cells)
            };
            range.map(row).collect()
        });
        div()
            .h(px(HEIGHT))
            .w_full()
            .px_2()
            .py_1()
            .text_size(px(PICTURE - 2.0))
            .child(rows.track_scroll(&self.scroll).size_full())
    }
}

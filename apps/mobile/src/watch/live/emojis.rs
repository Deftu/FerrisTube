use std::rc::Rc;

use ferristube_ui::chat::ChatEmojis;
use ferristube_ui::theme::Theme;
use gpui::prelude::*;
use gpui::{
    App, Div, Global, ObjectFit, Pixels, Role, SharedString, UniformListScrollHandle, Window, div, img, px,
    uniform_list,
};

use crate::press::Touchable;

// All guessed.
const CELL: f32 = 48.0;
const PICTURE: f32 = 28.0;
const SIDE: f32 = 8.0;
const LOCKED: f32 = 0.35;

// How much of the screen the emojis cover, in place of a keyboard. A chat makes room for them.
#[derive(Default)]
pub struct Covered(pub Pixels);

impl Global for Covered {}

// What a chat or a comment lets people pick, in rows across `width`. Members' emojis are there for others too, but do
// nothing.
pub fn emoji_grid(
    emojis: &ChatEmojis,
    width: Pixels,
    scroll: &UniformListScrollHandle,
    theme: &Theme,
    on_pick: impl Fn(&SharedString, &mut Window, &mut App) + 'static,
) -> Div {
    #[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "a screen isn't that wide")]
    let columns = (((width - px(2.0 * SIDE)) / px(CELL)) as usize).max(1);
    let (all, theme, on_pick) = (emojis.all.clone(), theme.clone(), Rc::new(on_pick));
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
                    .id(index)
                    .role(Role::Button)
                    .aria_label(choice.text.clone())
                    .flex_1()
                    .h(px(CELL))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded_full()
                    .child(picture);
                if choice.is_locked {
                    return cell.opacity(LOCKED);
                }
                let (on_pick, text) = (on_pick.clone(), choice.text.clone());
                cell.lights_up(&theme).on_click(move |_, window, cx| on_pick(&text, window, cx))
            });
            let cells: Vec<_> = cells.collect();
            // The last row keeps the columns of the ones above it.
            let missing = columns - cells.len();
            div().w_full().flex().children(cells).children((0..missing).map(|_| div().flex_1()))
        };
        range.map(row).collect()
    });
    div().size_full().px(px(SIDE)).text_size(px(PICTURE - 4.0)).child(rows.track_scroll(scroll).size_full())
}

use ferristube_backend::{Word, word_or};
use ferristube_text as text;
use ferristube_ui::icons::Icon;
use ferristube_ui::text_input::TextInput;
use ferristube_ui::theme::Theme;
use gpui::prelude::*;
use gpui::{
    App, Context, DispatchPhase, Div, Entity, Focusable, HitboxBehavior, KeyBinding, LongPressEvent, SharedString,
    TextInputAction, TextInputConfiguration, TouchPhase, Window, actions, canvas, div, px,
};

use crate::letters::around;
use crate::top_bar::icon_button;

const HEIGHT: f32 = 32.0;
// For a field of one line, whose key on the keyboard does what its button does.
pub const SUBMITS: &str = "Searching";

actions!(phone_search, [Submit]);

pub fn bind_keys(cx: &mut App) {
    cx.bind_keys([KeyBinding::new("enter", Submit, Some(SUBMITS))]);
}

// What people type a search into, with the key for it on the keyboard.
pub fn search_input<T: 'static>(placeholder: SharedString, cx: &mut Context<T>) -> Entity<TextInput> {
    let keyboard = TextInputConfiguration {
        suggestions: true,
        autocorrect: false,
        input_action: TextInputAction::Search,
        ..TextInputConfiguration::default()
    };
    cx.new(|cx| TextInput::new(placeholder, cx).with_keyboard(keyboard))
}

pub fn focus(input: &Entity<TextInput>, window: &mut Window, cx: &mut App) {
    window.focus(&input.focus_handle(cx), cx);
    window.request_virtual_keyboard();
}

// The field in a page's top bar.
pub fn search_field<T: 'static>(
    input: &Entity<TextInput>,
    theme: &Theme,
    on_submit: fn(&mut T, &mut Window, &mut Context<T>),
    on_clear: fn(&mut T, &mut Window, &mut Context<T>),
    cx: &Context<T>,
) -> Div {
    let has_text = !input.read(cx).text().is_empty();
    div()
        .key_context(SUBMITS)
        .on_action(cx.listener(move |page, _: &Submit, window, cx| on_submit(page, window, cx)))
        .flex_1()
        .min_w_0()
        .h(px(around(HEIGHT, 16.0)))
        .pl_4()
        .flex()
        .items_center()
        .rounded_full()
        .bg(theme.chip)
        .text_size(px(16.0))
        .child(div().relative().flex_1().min_w_0().h_full().child(input.clone()).child(menu_area(input.clone())))
        .when(has_text, |field| {
            field.child(
                icon_button(
                    "clear",
                    Icon::Close,
                    word_or(Word::ClearSearch, text::search::CLEAR_FIELD.get(), cx),
                    20.0,
                    theme,
                )
                .size(px(HEIGHT))
                .on_click(cx.listener(move |page, _, window, cx| on_clear(page, window, cx))),
            )
        })
}

// A finger that stays opens the menu with Paste.
pub fn menu_area(input: Entity<TextInput>) -> impl IntoElement {
    canvas(
        |bounds, window, _| window.insert_hitbox(bounds, HitboxBehavior::Normal),
        move |_, hitbox, window, _| {
            window.on_mouse_event(move |event: &LongPressEvent, phase, window, cx| {
                let is_start = event.phase == TouchPhase::Started && phase == DispatchPhase::Bubble;
                if is_start && hitbox.is_hovered(window) {
                    window.prevent_default();
                    cx.stop_propagation();
                    input.update(cx, |input, cx| input.open_touch_menu(event.start_position, window, cx));
                }
            });
        },
    )
    .absolute()
    .inset_0()
}

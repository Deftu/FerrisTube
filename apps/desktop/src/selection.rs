use gpui::{App, ClipboardItem, Hsla, KeystrokeEvent, WeakEntity, Window};

use crate::root::Root;
use crate::text_input::is_typing;
use crate::theme::Theme;

pub fn color(cx: &App) -> Hsla {
    Hsla::from(cx.global::<Theme>().link).opacity(0.4)
}

pub fn copy(window: &mut Window, cx: &mut App) {
    window.copy_selected_text(cx, |text, _, cx| cx.write_to_clipboard(ClipboardItem::new_string(text)));
}

// Comes before everything else that wants a key.
pub fn on_key(root: &WeakEntity<Root>, event: &KeystrokeEvent, window: &mut Window, cx: &mut App) {
    let modifiers = event.keystroke.modifiers;
    let key = event.keystroke.key.as_str();
    let is_command = modifiers.secondary(cx) && !modifiers.shift && !modifiers.alt;
    let is_typing = is_typing(window);
    let has_selection = window.has_text_selection();
    match key {
        // The menu that was opened for the selection closes first.
        "escape" if has_selection && !root.read_with(cx, |root, _| root.is_menu_open()).unwrap_or(false) => {
            window.clear_text_selection(cx);
        }
        "c" if is_command && has_selection => copy(window, cx),
        "a" if is_command && !has_binding(event, window, cx) => window.select_all_text(cx),
        _ => {
            if has_selection && is_typing {
                window.clear_text_selection(cx);
            }
            return;
        }
    }
    cx.stop_propagation();
}

// Typing has its own, and so do pages with rows to select.
fn has_binding(event: &KeystrokeEvent, window: &Window, cx: &App) -> bool {
    let keymap = cx.key_bindings();
    let input = std::slice::from_ref(&event.keystroke);
    let (bindings, _) = keymap.borrow().bindings_for_input(input, &window.context_stack());
    !bindings.is_empty()
}

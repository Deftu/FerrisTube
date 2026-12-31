use gpui::{BackGestureEvent, BackGesturePhase, Context, KeystrokeEvent, Subscription, Window};

use crate::shell::Shell;

// For a keyboard that is connected, before anything on the page hears of it.
pub fn listen(cx: &mut Context<Shell>) -> Subscription {
    let shell = cx.weak_entity();
    cx.intercept_keystrokes(move |event, window, cx| {
        if shell.update(cx, |shell, cx| on_key(shell, event, window, cx)).unwrap_or(false) {
            cx.stop_propagation();
        }
    })
}

// Returns whether the key was for the app.
fn on_key(shell: &mut Shell, event: &KeystrokeEvent, window: &mut Window, cx: &mut Context<Shell>) -> bool {
    if event.keystroke.modifiers.modified() {
        return false;
    }
    let key = event.keystroke.key.as_str();
    if key == "escape" {
        // On its own, Android would take it for the back button and leave the app.
        for phase in [BackGesturePhase::Started, BackGesturePhase::Committed] {
            let event = BackGestureEvent { phase, progress: 1.0, ..BackGestureEvent::default() };
            shell.on_back(&event, window, cx);
        }
        return true;
    }
    // Somebody writes.
    window.focused(cx).is_none() && shell.press_key(key, cx)
}

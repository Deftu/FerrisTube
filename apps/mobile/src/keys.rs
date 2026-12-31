use gpui::{
    BackGestureEvent, BackGesturePhase, Context, KeystrokeEvent, Pixels, PlatformInput, Point, ScrollDelta,
    ScrollEvent, Subscription, Window, point, px,
};

use crate::shell::Shell;

// In the lines of a wheel. So many stand for a whole screen, of which a little stays in sight.
const SCREEN: f32 = 4_294_967_296.0;
const ARROW: f32 = 1.5;
// Further than any page goes.
const FAR: f32 = 1e7;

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
    window.focused(cx).is_none() && shell.press_key(key, window, cx)
}

// Scrolls whatever is at this place, like a wheel there. Returns whether it's a key for that.
pub fn scroll(key: &str, position: Point<Pixels>, window: &Window, cx: &mut Context<Shell>) -> bool {
    let lines = |lines: f32| ScrollDelta::Lines(point(0.0, lines));
    let to_end = |way: f32| ScrollDelta::Pixels(point(px(0.0), px(way)));
    let delta = match key {
        "up" => lines(ARROW),
        "down" => lines(-ARROW),
        "pageup" => lines(SCREEN),
        "pagedown" | "space" => lines(-SCREEN),
        "home" => to_end(FAR),
        "end" => to_end(-FAR),
        _ => return false,
    };
    let event = ScrollEvent { position, delta, ..ScrollEvent::default() };
    // What scrolls can belong to the shell, which is busy until the key is done.
    window.defer(cx, move |window, cx| {
        window.dispatch_event(PlatformInput::Scroll(event), cx);
    });
    true
}

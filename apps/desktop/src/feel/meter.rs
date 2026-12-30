use std::time::{Duration, Instant};

use gpui::prelude::*;
use gpui::{AnyWindowHandle, App, Direction, Div, EntityId, Global, SharedString, Task, Window, div, px};

use crate::theme::{black, white};

const PERIOD: Duration = Duration::from_millis(500);

// How many frames the window really shows. It's drawn again only when the number changes, so a still window stays still.
#[derive(Default)]
pub struct FrameMeter {
    window: Option<AnyWindowHandle>,
    // When it was last counted, and up to which frame.
    since: Option<(Instant, u64)>,
    text: SharedString,
    // Who showed the number since it last changed. Never more than the corner and the player's stats.
    readers: Vec<EntityId>,
    // Whether one of the frames since then may be there only for a new number.
    has_own_frame: bool,
    // Counts for as long as somebody shows the number.
    clock: Option<Task<()>>,
}

impl Global for FrameMeter {}

impl FrameMeter {
    // Once for the window whose frames count.
    pub fn start(window: &Window, cx: &mut App) {
        cx.set_global(Self { window: Some(window.window_handle()), ..Self::default() });
    }

    // Empty until there is something to count.
    pub fn read(window: &Window, cx: &mut App) -> SharedString {
        let reader = window.current_view();
        let handle = window.window_handle();
        if cx.try_global::<Self>().is_none_or(|meter| meter.window != Some(handle)) {
            return SharedString::default();
        }
        if cx.global::<Self>().clock.is_none() {
            let clock = cx.spawn(async move |cx| {
                loop {
                    cx.background_executor().timer(PERIOD).await;
                    if !handle.update(cx, |_, window, cx| Self::count(window, cx)).unwrap_or(false) {
                        break;
                    }
                }
            });
            let meter = cx.global_mut::<Self>();
            meter.since = Some((Instant::now(), window.present_count()));
            meter.clock = Some(clock);
        }
        let meter = cx.global_mut::<Self>();
        if !meter.readers.contains(&reader) {
            meter.readers.push(reader);
        }
        meter.text.clone()
    }

    // Returns whether anybody still shows it.
    fn count(window: &Window, cx: &mut App) -> bool {
        let count = window.present_count();
        let meter = cx.global_mut::<Self>();
        // The last number was drawn by nobody.
        if meter.readers.is_empty() {
            (meter.since, meter.clock, meter.text) = (None, None, SharedString::default());
            return false;
        }
        let Some((since, before)) = meter.since.replace((Instant::now(), count)) else { return true };
        let frames = count.saturating_sub(before);
        let is_still = frames <= u64::from(meter.has_own_frame);
        let rate = if is_still { 0.0 } else { frames as f32 / since.elapsed().as_secs_f32() };
        let text = format!("{rate:.0} fps");
        meter.has_own_frame = meter.text != text;
        if meter.has_own_frame {
            meter.text = text.into();
            while let Some(reader) = cx.global_mut::<Self>().readers.pop() {
                cx.notify(reader);
            }
        }
        true
    }

    pub fn view(window: &Window, cx: &mut App) -> Option<Div> {
        let text = Self::read(window, cx);
        (!text.is_empty()).then(|| {
            let text = div()
                .absolute()
                .left_2()
                .bottom_2()
                .px_2()
                .py_1()
                .rounded(px(4.0))
                .bg(black(0.7))
                .text_color(white(1.0))
                .text_size(px(12.0))
                .line_height(px(16.0))
                .child(text);
            // Away from the guide, on pages that start on the right too.
            div().absolute().inset_0().direction(Direction::LeftToRight).child(text)
        })
    }
}

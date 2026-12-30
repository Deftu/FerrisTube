use std::time::{Duration, Instant};

use gpui::prelude::*;
use gpui::{App, Direction, Div, EntityId, Global, SharedString, Window, WindowId, div, px};

use crate::theme::{black, white};

const PERIOD: Duration = Duration::from_millis(500);
// Nothing was drawn for a while, which would count as slow.
const REST: Duration = Duration::from_millis(1500);

// How many frames the window really shows. It never asks for one: the number changes with whatever else is drawn.
#[derive(Default)]
pub struct FrameMeter {
    window: Option<WindowId>,
    since: Option<(Instant, u64)>,
    text: SharedString,
    // Who showed the number since it last changed. Never more than the corner and the player's stats.
    readers: Vec<EntityId>,
}

impl Global for FrameMeter {}

impl FrameMeter {
    // Once for the window whose frames count.
    pub fn start(window: &mut Window, cx: &mut App) {
        cx.set_global(Self { window: Some(window.window_handle().window_id()), ..Self::default() });
        window.listen_for_presents(|_, cx| {
            let meter = cx.global::<Self>();
            if meter.readers.is_empty() || meter.since.is_none_or(|(since, _)| since.elapsed() < PERIOD) {
                return;
            }
            // Only the picture of a video is about to change, so the number has to be drawn along with it.
            while let Some(reader) = cx.global_mut::<Self>().readers.pop() {
                cx.notify(reader);
            }
        });
    }

    // Empty until there is something to count.
    pub fn read(window: &Window, cx: &mut App) -> SharedString {
        let id = window.window_handle().window_id();
        let count = window.present_count();
        let reader = window.current_view();
        let Some(meter) = cx.try_global::<Self>().filter(|meter| meter.window == Some(id)) else {
            return SharedString::default();
        };
        let elapsed = meter.since.map(|(since, _)| since.elapsed());
        let meter = cx.global_mut::<Self>();
        if !meter.readers.contains(&reader) {
            meter.readers.push(reader);
        }
        match (meter.since, elapsed) {
            (Some((_, before)), Some(elapsed)) if elapsed >= PERIOD => {
                if elapsed < REST {
                    let rate = (count - before) as f32 / elapsed.as_secs_f32();
                    meter.text = format!("{rate:.0} fps").into();
                }
                meter.since = Some((Instant::now(), count));
            }
            (None, _) => meter.since = Some((Instant::now(), count)),
            _ => {}
        }
        meter.text.clone()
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

use gpui::prelude::*;
use gpui::{App, Bounds, Pixels, SharedString, Window, canvas, fill, point, px, rgb, size};

use super::UserExtensions;

const MOMENT: f32 = 4.0;
const LEAST: f32 = 2.0;

// Of the bar's length. About as wide as a moment is drawn.
const REACH: f64 = 0.01;

impl UserExtensions {
    // What a mark at this time says. A moment is hard to hit, so it comes before a span.
    pub fn mark_at(&self, time: f64, duration: f64) -> Option<&SharedString> {
        let marks = || self.markers().filter(|marker| !marker.label.is_empty());
        let away = |start: f64| (start - time).abs();
        let moments = marks().filter(|marker| marker.end.is_none() && away(marker.start) <= duration * REACH);
        let nearest = moments.min_by(|a, b| away(a.start).total_cmp(&away(b.start)));
        let span = || marks().find(|marker| marker.end.is_some_and(|end| (marker.start..end).contains(&time)));
        Some(&nearest.or_else(span)?.label)
    }
}

// What extensions mark on the progress bar of a video that takes this long. Spans keep to the lower half of the bar, so
// that segments of SponsorBlock stay visible above them.
pub fn render_marks(duration: f64, cx: &App) -> Option<impl IntoElement + use<>> {
    if duration <= 0.0 {
        return None;
    }
    UserExtensions::get(cx).markers().next()?;
    #[expect(clippy::cast_possible_truncation, reason = "a share needs no more")]
    let share = move |time: f64| (time / duration).clamp(0.0, 1.0) as f32;
    let paint = move |bar: Bounds<Pixels>, (), window: &mut Window, cx: &mut App| {
        let (width, height) = (bar.size.width, bar.size.height);
        for marker in UserExtensions::get(cx).markers().filter(|marker| marker.start <= duration) {
            let start = share(marker.start);
            let area = match marker.end.map(share) {
                Some(end) => Bounds::new(
                    point(bar.left() + width * start, bar.top() + height / 2.0),
                    size((width * (end - start)).max(px(LEAST)), height / 2.0),
                ),
                None => {
                    Bounds::new(point(bar.left() + (width - px(MOMENT)) * start, bar.top()), size(px(MOMENT), height))
                }
            };
            window.paint_quad(fill(area, rgb(marker.colour)));
        }
    };
    Some(canvas(|_, _, _| (), paint).absolute().inset_0())
}

use gpui::prelude::*;
use gpui::{App, Bounds, Pixels, SharedString, Window, canvas, fill, point, px, rgb, size};

use super::view::PlayerView;
use crate::user_extensions::{MarkerView, UserExtensions};

const MOMENT: f32 = 4.0;

impl PlayerView {
    // Spans keep to the lower half of the bar, so that segments of SponsorBlock stay visible above them.
    pub(super) fn render_markers(&self, duration: f64, cx: &App) -> Option<impl IntoElement + use<>> {
        let share = |time: f64| (time / duration).clamp(0.0, 1.0) as f32;
        let mark = |marker: &MarkerView| {
            let end = marker.end.map(share);
            (share(marker.start), end, rgb(marker.colour))
        };
        let there = UserExtensions::get(cx).markers().filter(|marker| marker.start <= duration);
        let marks: Vec<_> = there.map(mark).collect();
        if marks.is_empty() {
            return None;
        }
        let paint = move |bar: Bounds<Pixels>, (), window: &mut Window, _: &mut App| {
            let (width, height) = (bar.size.width, bar.size.height);
            for &(start, end, colour) in &marks {
                let area = match end {
                    Some(end) => Bounds::new(
                        point(bar.left() + width * start, bar.top() + height / 2.0),
                        size((width * (end - start)).max(px(2.0)), height / 2.0),
                    ),
                    None => Bounds::new(
                        point(bar.left() + (width - px(MOMENT)) * start, bar.top()),
                        size(px(MOMENT), height),
                    ),
                };
                window.paint_quad(fill(area, colour));
            }
        };
        Some(canvas(|_, _, _| (), paint).absolute().inset_0())
    }

    // `reach` is how many seconds a single moment is wide.
    pub(super) fn marker_at(&self, position: f64, reach: f64, cx: &App) -> Option<SharedString> {
        if self.is_or_was_live() || self.is_ad() {
            return None;
        }
        let markers = || UserExtensions::get(cx).markers().filter(|marker| !marker.label.is_empty());
        let moments = markers().filter(|marker| marker.end.is_none() && (marker.start - position).abs() <= reach);
        let nearest = moments.min_by(|a, b| (a.start - position).abs().total_cmp(&(b.start - position).abs()));
        let spans = || markers().find(|marker| marker.end.is_some_and(|end| (marker.start..end).contains(&position)));
        nearest.or_else(spans).map(|marker| marker.label.clone())
    }
}

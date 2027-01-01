use gpui::prelude::*;
use gpui::{Div, SharedString, div, px};

use crate::icons::Icon;
use crate::theme::Theme;

// Between the parts, as YouTube sends them.
pub const DOT: &str = " • ";
const GAP: f32 = 8.0;

// How often a video was watched and when it came out, as YouTube's cards write it: "▷ 569K  2mo ago".
#[derive(Default)]
pub struct CardDetails {
    count: Option<SharedString>,
    // It counts views, and not who is watching right now.
    is_views: bool,
    rest: Option<SharedString>,
}

impl CardDetails {
    // The first `views_length` bytes of `details` are the views.
    pub fn new(details: &str, views_length: usize, has_bare_views: bool) -> Self {
        let (count, rest) = details.split_at_checked(views_length).unwrap_or(("", details));
        // In another language the word stays, and then says what the icon would.
        let number = count.strip_suffix(" views").or_else(|| count.strip_suffix(" view"));
        let number = number.filter(|number| number.starts_with(|c: char| c.is_ascii_digit()) && !number.contains(' '));
        let is_views = has_bare_views || number.is_some();
        let rest: Vec<_> = rest.split(DOT).filter(|part| !part.is_empty()).map(shorten_age).collect();
        Self {
            count: (!count.is_empty()).then(|| number.unwrap_or(count).to_owned().into()),
            is_views,
            rest: (!rest.is_empty()).then(|| rest.join("  ").into()),
        }
    }

    pub fn view(&self, hides_counts: bool, theme: &Theme) -> Option<Div> {
        let count = self.count.as_ref().filter(|_| !hides_counts);
        if count.is_none() && self.rest.is_none() {
            return None;
        }
        let count = count.map(|count| {
            div()
                .flex()
                .flex_none()
                .items_center()
                .gap_1()
                .when(self.is_views, |views| views.child(Icon::PlayOutline.view(12.0, theme.text_secondary)))
                .child(count.clone())
        });
        let rest = self.rest.as_ref().map(|rest| div().min_w_0().truncate().child(rest.clone()));
        Some(div().flex().min_w_0().gap(px(GAP)).children(count).children(rest))
    }
}

// "3 months ago" is "3mo ago" on a card and below a video.
pub fn shorten_age(age: &str) -> String {
    let shorten = || {
        let (start, unit) = age.strip_suffix(" ago")?.rsplit_once(' ')?;
        let unit = match unit.strip_suffix('s').unwrap_or(unit) {
            "year" => "y",
            "month" => "mo",
            "week" => "w",
            "day" => "d",
            "hour" => "h",
            "minute" => "\u{a0}min",
            _ => return None,
        };
        start.ends_with(|c: char| c.is_ascii_digit()).then(|| format!("{start}{unit} ago"))
    };
    shorten().unwrap_or_else(|| age.to_owned())
}

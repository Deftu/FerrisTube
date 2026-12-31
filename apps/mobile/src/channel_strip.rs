use std::rc::Rc;

use ferristube_innertube::Subscription;
use ferristube_ui::theme::Theme;
use gpui::prelude::*;
use gpui::{App, Div, ImageSource, Role, ScrollHandle, SharedString, Stateful, Window, div, px, rgb};

use crate::letters::{are_large, grown};
use crate::press::Touchable;
use crate::video_row::avatar;

// Measured on YouTube's page of October 2026.
pub const STRIP: f32 = 96.0;
const PICTURE: f32 = 56.0;
const EACH: f32 = 72.0;
// With large letters.
const WIDE: f32 = 104.0;
const ABOVE: f32 = 8.0;
const ABOVE_NAME: f32 = 4.0;
const NAME_LINE: f32 = 16.0;
const DOT: f32 = 12.0;
const RIM: f32 = 2.0;
const BLUE: u32 = 0x3ea6ff;

// A channel that the person follows, above the newest videos.
pub struct Followed {
    pub id: SharedString,
    name: SharedString,
    picture: Option<ImageSource>,
    has_new: bool,
}

impl From<Subscription> for Followed {
    fn from(channel: Subscription) -> Self {
        Self {
            id: channel.id.into(),
            name: channel.name.into(),
            picture: channel.avatar.map(Into::into),
            has_new: channel.has_new || channel.is_live,
        }
    }
}

pub fn channel_strip(
    channels: &[Followed],
    scroll: &ScrollHandle,
    theme: &Theme,
    on_open: impl Fn(&SharedString, &mut Window, &mut App) + 'static,
) -> Stateful<Div> {
    let on_open = Rc::new(on_open);
    let channels = channels.iter().enumerate().map(|(index, channel)| {
        let (on_open, id) = (on_open.clone(), channel.id.clone());
        let dot = channel.has_new.then(|| {
            let rim = div().absolute().right_0().bottom_0().size(px(DOT + 2.0 * RIM)).rounded_full();
            rim.p(px(RIM)).bg(theme.background).child(div().size_full().rounded_full().bg(rgb(BLUE)))
        });
        div()
            .id(index)
            .role(Role::Button)
            .aria_label(channel.name.clone())
            .flex_none()
            .w(px(if are_large() { WIDE } else { EACH }))
            .h_full()
            .pt(px(ABOVE))
            .flex()
            .flex_col()
            .items_center()
            .gap(px(ABOVE_NAME))
            .rounded(px(8.0))
            .lights_up(theme)
            .on_click(move |_, window, cx| on_open(&id, window, cx))
            .child(div().relative().child(avatar(channel.picture.clone(), PICTURE, theme)).children(dot))
            .child(
                div()
                    .w_full()
                    .px_1()
                    .truncate()
                    .text_center()
                    .text_size(px(12.0))
                    .line_height(px(NAME_LINE))
                    .text_color(theme.text_secondary)
                    .child(channel.name.clone()),
            )
    });
    div()
        .id("channels")
        .h(px(grown(STRIP, &[(12.0, NAME_LINE)])))
        .w_full()
        .px_1()
        .flex()
        .overflow_x_scroll()
        .restrict_scroll_to_axis()
        .track_scroll(scroll)
        .children(channels.collect::<Vec<_>>())
}

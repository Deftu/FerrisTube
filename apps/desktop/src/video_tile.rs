use gpui::prelude::*;
use gpui::{Context, Div, EventEmitter, FontWeight, MouseButton, MouseDownEvent, SharedString, Stateful, div, px};

use crate::cards::{CardView, VIDEO_ASPECT, hides_counts};
use crate::navigation::PageEvent;
use crate::streamer::channel_label;
use crate::theme::{Theme, white};

const TITLE: f32 = 16.5;
const TITLE_LINE: f32 = 19.8;
const DETAILS: f32 = 14.3;
const DETAILS_LINE: f32 = 17.0;
// Under the picture: two lines of the title, the channel and the views.
pub const TILE_TEXT: f32 = 8.0 + 2.0 * TITLE_LINE + 4.0 + 2.0 * DETAILS_LINE;
// What the pointer is on lights up past its own edges.
const RING: f32 = 8.0;
const GROUP: &str = "end-video";

// How YouTube's player shows other videos, over a dark background. Nothing for what isn't a video or a list of them.
pub fn video_tile<T: EventEmitter<PageEvent>>(
    index: usize,
    card: &CardView,
    width: f32,
    theme: &Theme,
    cx: &Context<T>,
) -> Option<Stateful<Div>> {
    let height = width / VIDEO_ASPECT;
    let (title, channel, details, picture): (SharedString, _, _, _) = match card {
        CardView::Video(video) => {
            let (title, image) = video.look(cx);
            (
                title,
                video.channel.as_ref().map(|name| channel_label(name, video.channel_id.as_ref(), cx)),
                video.visible_details(cx).cloned(),
                video.thumbnail.view_of(image, width, height, theme),
            )
        }
        CardView::Short(short) => {
            let details = short.details.clone().filter(|_| !hides_counts(cx));
            let picture = short.thumbnail.view_of(short.picture(cx), width, height, theme);
            (short.label(cx), None, details, picture)
        }
        CardView::Playlist(playlist) => {
            let picture = playlist.thumbnail.view(width, height, theme, cx);
            let channel = playlist.channel.as_ref().map(|name| channel_label(name, playlist.channel_id.as_ref(), cx));
            (playlist.title.clone(), channel, playlist.details.clone(), picture)
        }
        CardView::Channel(_) | CardView::Game(_) | CardView::Post(_) => return None,
    };
    let subject = card.subject();
    let place = subject.place();
    let line = |text: SharedString| {
        div().truncate().text_size(px(DETAILS)).line_height(px(DETAILS_LINE)).text_color(white(0.7)).child(text)
    };
    let ring = div()
        .id("ring")
        .absolute()
        .inset(px(-RING))
        .rounded(px(RING))
        .group_hover(GROUP, |style| style.bg(white(0.1)))
        .group_active(GROUP, |style| style.bg(white(0.2)));
    Some(
        div()
            .id((GROUP, index))
            .group(GROUP)
            .relative()
            .w(px(width))
            .h(px(height + TILE_TEXT))
            .flex_none()
            .cursor_pointer()
            .child(ring)
            .child(picture)
            .child(
                div()
                    .mt_2()
                    .line_clamp(2)
                    .text_ellipsis()
                    .text_size(px(TITLE))
                    .line_height(px(TITLE_LINE))
                    .font_weight(FontWeight::MEDIUM)
                    .child(title),
            )
            .children(channel.map(|channel| line(channel).mt_1()))
            .children(details.map(line))
            .on_click(cx.listener(move |_, _, _, cx| {
                cx.stop_propagation();
                cx.emit(PageEvent::Go(place.clone()));
            }))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |_, event: &MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                    cx.emit(PageEvent::Menu(subject.menu(event.position, cx)));
                }),
            ),
    )
}

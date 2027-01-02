use std::rc::Rc;

use ferristube_innertube::PostPicture;
use ferristube_text as text;
use ferristube_ui::theme::{Theme, black, white};
use gpui::prelude::*;
use gpui::{Context, ImageSource, ObjectFit, Role, ScrollHandle, SharedString, div, img, px};

use super::{PostCard, RADIUS, SIDE, deed};
use crate::destination::PageEvent;

// Guessed. A taller picture is cut in a list.
const TALLEST: f32 = 1.25;
const LOWEST: f32 = 0.3;
// So that the next of several pictures shows a little.
const ONE_OF_MANY: f32 = 0.86;

pub struct Pictures {
    all: Vec<Picture>,
    // The largest ones there are.
    full: Rc<[SharedString]>,
    scroll: ScrollHandle,
}

struct Picture {
    image: ImageSource,
    // Its height, for a width of 1.
    shape: f32,
    // "1/4"
    place: SharedString,
}

impl Pictures {
    pub fn new(pictures: Vec<PostPicture>) -> Self {
        let count = pictures.len();
        let full = pictures.iter().map(|picture| picture.full.clone().into()).collect();
        let all = pictures.into_iter().enumerate().map(|(index, picture)| Picture {
            #[expect(clippy::cast_precision_loss, reason = "no picture is that large")]
            shape: (picture.height as f32 / picture.width.max(1) as f32).clamp(LOWEST, TALLEST),
            image: picture.url.into(),
            place: format!("{}/{count}", index + 1).into(),
        });
        Self { all: all.collect(), full, scroll: ScrollHandle::new() }
    }

    pub(super) fn view(&self, width: f32, theme: &Theme, cx: &Context<PostCard>) -> impl IntoElement + use<> {
        let whole = width - 2.0 * SIDE;
        let is_one = self.all.len() == 1;
        let each = if is_one { whole } else { whole * ONE_OF_MANY };
        // All as tall as the first one, as they stand beside each other.
        let height = self.all.first().map_or(0.0, |picture| picture.shape * each);
        let pictures = self.all.iter().enumerate().map(|(index, picture)| {
            let open = PageEvent::Pictures(self.full.clone(), index);
            let place = div()
                .absolute()
                .top_2()
                .right_2()
                .px_2()
                .rounded_full()
                .bg(black(0.6))
                .text_color(white(1.0))
                .text_size(px(12.0))
                .line_height(px(20.0))
                .child(picture.place.clone());
            div()
                .id(("picture", index))
                .role(Role::Button)
                .aria_label(text::posts::OPEN_PICTURE.get())
                .relative()
                .flex_none()
                .w(px(each))
                .h(px(height))
                .rounded(px(RADIUS))
                .overflow_hidden()
                .bg(theme.chip)
                .on_click(deed(cx, move |_, cx| cx.emit(open.clone())))
                .child(
                    img(picture.image.clone())
                        .size_full()
                        .aspect_ratio(each / height.max(1.0))
                        .rounded(px(RADIUS))
                        .object_fit(ObjectFit::Cover),
                )
                .when(!is_one, |picture| picture.child(place))
        });
        div()
            .id("pictures")
            .role(Role::Group)
            .aria_label(text::posts::PICTURES.get())
            .w_full()
            .px(px(SIDE))
            .flex()
            .gap_2()
            .overflow_x_scroll()
            .restrict_scroll_to_axis()
            .track_scroll(&self.scroll)
            .children(pictures)
    }
}

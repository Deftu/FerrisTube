use std::cell::Cell;
use std::rc::Rc;

use ferristube_innertube::PostPicture;
use gpui::prelude::*;
use gpui::{
    Context, Div, EventEmitter, ImageSource, ObjectFit, SharedString, Stateful, div, img, px, transparent_black,
};

use super::{PostCard, RADIUS};
use crate::context_menu::Action;
use crate::form::focusable;
use crate::icons::Icon;
use crate::navigation::PageEvent;
use crate::theme::{Theme, black, white};

// Taller pictures are cut off.
const TALLEST: f32 = 1.25;
const ARROW: f32 = 40.0;

// One picture at a time, all in the same frame.
pub struct Pictures {
    all: Vec<Picture>,
    // The largest ones there are.
    full: Rc<[SharedString]>,
    shown: Cell<usize>,
}

struct Picture {
    source: ImageSource,
    // Its height for each pixel of width.
    aspect: f32,
    // "1/4"
    place: SharedString,
}

impl Pictures {
    pub fn new(pictures: Vec<PostPicture>) -> Self {
        let count = pictures.len();
        let full = pictures.iter().map(|picture| picture.full.clone().into()).collect();
        let all = pictures.into_iter().enumerate().map(|(index, picture)| Picture {
            source: picture.url.into(),
            aspect: (picture.height as f32 / picture.width as f32).min(TALLEST),
            place: format!("{}/{count}", index + 1).into(),
        });
        Self { all: all.collect(), full, shown: Cell::default() }
    }

    pub fn first(&self) -> Option<&ImageSource> {
        self.all.first().map(|picture| &picture.source)
    }

    // `post` is the one with these.
    pub fn view<T: EventEmitter<PageEvent>>(
        &self,
        post: &Rc<PostCard>,
        width: f32,
        theme: &Theme,
        cx: &Context<T>,
    ) -> Option<Stateful<Div>> {
        let count = self.all.len();
        let shown = self.shown.get();
        let picture = self.all.get(shown)?;
        // All of them get the same frame, so nothing below moves.
        let aspect = self.all.iter().map(|picture| picture.aspect).fold(0.0, f32::max);
        let height = (width * aspect).round();
        let full = self.full.clone();
        let arrow = |id: &'static str, icon: Icon, to: usize, label: &'static str| {
            let post = post.clone();
            focusable(id, theme)
                .absolute()
                .top(px((height - ARROW) / 2.0))
                .size(px(ARROW))
                .flex()
                .items_center()
                .justify_center()
                .rounded_full()
                .bg(black(0.6))
                .hover(|style| style.bg(black(0.8)))
                .aria_label(label)
                .child(icon.view(24.0, white(1.0)))
                .on_click(cx.listener(move |_, _, _, cx| {
                    cx.stop_propagation();
                    if let Some(pictures) = &post.pictures {
                        pictures.shown.set(to);
                    }
                    cx.notify();
                }))
        };
        let ring = theme.link;
        let frame = div()
            .id("picture")
            .relative()
            .tab_index(0)
            .w(px(width))
            .h(px(height))
            .rounded(px(RADIUS))
            .bg(theme.chip)
            .cursor_pointer()
            .border_2()
            .border_color(transparent_black())
            .focus_visible(move |style| style.border_color(ring))
            .aria_label("Open picture")
            .on_click(cx.listener(move |_, _, _, cx| {
                cx.stop_propagation();
                cx.emit(PageEvent::Act(Action::ShowPictures(full.clone(), shown)));
            }))
            .child(img(picture.source.clone()).size_full().rounded(px(RADIUS)).object_fit(if count > 1 {
                ObjectFit::Contain
            } else {
                ObjectFit::Cover
            }))
            .when(count > 1, |frame| {
                frame.child(
                    div()
                        .absolute()
                        .top_2()
                        .right_2()
                        .px_2()
                        .rounded_full()
                        .bg(black(0.6))
                        .text_color(white(1.0))
                        .text_size(px(12.0))
                        .line_height(px(20.0))
                        .child(picture.place.clone()),
                )
            })
            .when(shown > 0, |frame| {
                frame.child(arrow("previous-picture", Icon::Back, shown - 1, "Previous picture").left_2())
            })
            .when(shown + 1 < count, |frame| {
                frame.child(arrow("next-picture", Icon::Forward, shown + 1, "Next picture").right_2())
            });
        Some(frame)
    }
}

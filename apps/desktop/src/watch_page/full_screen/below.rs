use gpui::prelude::*;
use gpui::{
    AnyElement, Bounds, Context, Div, Hitbox, HitboxBehavior, MouseButton, Pixels, ScrollHandle, Size, Stateful,
    StyleRefinement, Window, canvas, div, fill, linear_color_stop, linear_gradient, point, px, size,
};

use super::super::WatchPage;
use super::super::related::Grid;
use crate::icons::Icon;
use crate::player::BACKDROP;
use crate::theme::{black, white};
use crate::tooltip::tooltip;

// Of the video, what stays free over the other ones.
const FREE: f32 = 0.3;
const FADE: f32 = 100.0;
const FADED: f32 = 0.75;
const DARKEST: f32 = 0.85;
const ARROW: f32 = 40.0;
const ARROW_BOTTOM: f32 = 8.0;

impl WatchPage {
    // Over the video, in a box that is scrolled in from below.
    pub(super) fn render_below(&mut self, stage: f32, view: Size<Pixels>, cx: &mut Context<Self>) -> Div {
        let height = f32::from(view.height);
        let free = FREE * height;
        let content = self.related.update(cx, |related, _| {
            related.is_endless = true;
            related.width = stage;
            related.grid = Some(Grid::new(stage, view.width, free));
            related.height()
        });
        let handle = self.full_screen.below.clone();
        let is_closed = self.full_screen.scrolled() <= 0.0;
        let uses_wheel = !is_closed || !self.player.read(cx).uses_wheel(cx);
        let scroller = div()
            .id("videos-below")
            .size_full()
            .overflow_hidden()
            .when(uses_wheel, |scroller| scroller.overflow_y_scroll().restrict_scroll_to_axis())
            .track_scroll(&handle)
            .child(div().flex_none().h(px(height)))
            .child(self.related.clone().cached(StyleRefinement::default().w_full().h(content)));
        div()
            .absolute()
            .inset_0()
            .direction(cx.direction())
            // The wheel would also change the volume of the video behind it.
            .when(!is_closed, |layer| layer.on_scroll(|_, _, cx| cx.stop_propagation()))
            .child(shade(handle, height, free))
            .child(scroller)
    }

    pub(super) fn open_below(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let open = f32::from(window.viewport_size().height) * (1.0 - FREE);
        let missing = open - self.full_screen.scrolls_to();
        self.full_screen.below.glide_by(point(px(0.0), px(missing)), window, cx);
        cx.notify();
    }

    pub(super) fn close_below(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let open = self.full_screen.scrolls_to();
        self.full_screen.below.glide_by(point(px(0.0), px(-open)), window, cx);
        cx.notify();
    }

    pub(super) fn render_arrow(&self, stage: f32, scrolled: f32, cx: &Context<Self>) -> Option<Stateful<Div>> {
        let player = self.player.read(cx);
        let (opacity, backdrop) = (player.extra_control(), player.backdrop(BACKDROP));
        (opacity > 0.0).then(|| {
            div()
                .id("more-videos")
                .group("more-videos")
                .absolute()
                .left(px((stage - ARROW) / 2.0))
                .bottom(px(ARROW_BOTTOM + scrolled))
                .size(px(ARROW))
                .flex()
                .items_center()
                .justify_center()
                .rounded_full()
                .bg(backdrop)
                .opacity(opacity)
                .cursor_pointer()
                .tooltip(tooltip("More videos"))
                .child(
                    div()
                        .absolute()
                        .inset(px(4.0))
                        .rounded_full()
                        .group_hover("more-videos", |style| style.bg(white(0.1))),
                )
                .child(Icon::ExpandLess.view(24.0, white(1.0)))
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_click(cx.listener(|this, _, window, cx| {
                    cx.stop_propagation();
                    this.open_below(window, cx);
                }))
        })
    }
}

// Behind the videos, from their upper edge to the bottom. Takes the clicks between them, and leaves the wheel.
fn shade(handle: ScrollHandle, height: f32, free: f32) -> AnyElement {
    let covered = move |bounds: Bounds<Pixels>| {
        let top = (height + f32::from(handle.offset().y)).max(free);
        let area = Bounds::new(point(bounds.left(), px(top)), size(bounds.size.width, px((height - top).max(0.0))));
        (area.size.height > px(0.0)).then_some(area)
    };
    let hit = covered.clone();
    let prepaint = move |bounds, window: &mut Window, _: &mut _| -> Option<Hitbox> {
        hit(bounds).map(|area| window.insert_hitbox(area, HitboxBehavior::BlockMouseExceptScroll))
    };
    let paint = move |bounds, _: Option<Hitbox>, window: &mut Window, _: &mut _| {
        let Some(area) = covered(bounds) else { return };
        let fade = px(FADE).min(area.size.height);
        let reached = FADED * (fade / px(FADE));
        let gradient = |from: f32, to: f32| {
            linear_gradient(180.0, linear_color_stop(black(from), 0.0), linear_color_stop(black(to), 1.0))
        };
        let upper = Bounds::new(area.origin, size(area.size.width, fade));
        let lower = Bounds::from_corners(point(area.left(), upper.bottom()), area.bottom_right());
        window.paint_quad(fill(upper, gradient(0.0, reached)));
        window.paint_quad(fill(lower, gradient(reached, DARKEST)));
    };
    canvas(prepaint, paint).absolute().inset_0().into_any_element()
}

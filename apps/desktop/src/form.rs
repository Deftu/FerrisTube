use gpui::prelude::*;
use gpui::{
    AnimationExt, AnimationPhase, App, BoxShadow, ClickEvent, Div, ElementId, MouseButton, Point, Rgba, Role,
    SharedString, SpringAnimation, SpringConfig, Stateful, Window, anchored, deferred, div, point, px, relative,
    transparent_black,
};

use crate::browser::open_in_browser;
use crate::icons::Icon;
use crate::motion::fade_in;
use crate::slider::{Slide, slide_area};
use crate::theme::{Theme, white};

const SLIDER: f32 = 160.0;
const DROPDOWN: f32 = 184.0;
const DROPDOWN_HEIGHT: f32 = 40.0;
const THUMB: f32 = 14.0;
const TEXT_ROOM: f32 = 6.0;
const TRACK: f32 = 36.0;
const TRACK_PADDING: f32 = 3.0;
// Above a dialog, which can have menus too.
const SHIELD_LAYER: usize = 4;
const MENU_LAYER: usize = 5;

// There in about 200 ms, and never past the end.
pub const GLIDE: SpringConfig = SpringConfig::new(1600.0, 80.0, 1.0);

// Only the picture, for a row that is a switch as a whole.
pub fn switch_track(is_on: bool, theme: &Theme) -> impl IntoElement + use<> {
    let (off, on) = (theme.text_secondary.opacity(0.5), theme.link);
    let hover = if is_on { on.opacity(0.85) } else { theme.text_secondary.opacity(0.7) };
    div()
        .w(px(TRACK))
        .h(px(20.0))
        .flex_none()
        .p(px(TRACK_PADDING))
        .rounded_full()
        .hover(move |style| style.bg(hover))
        .with_spring("track", SpringAnimation::new(GLIDE).to(AnimationPhase::from(is_on)), move |track, phase| {
            let thumb = div().size(px(THUMB)).rounded_full().bg(white(1.0)).shadow_sm();
            let end = px(TRACK - 2.0 * TRACK_PADDING - THUMB);
            track.bg(phase.interpolate_clamped(off, on)).child(thumb.ml(phase.interpolate_clamped(px(0.0), end)))
        })
}

// The caller opens it, and puts a `menu` below it then.
pub fn dropdown(id: impl Into<ElementId>, chosen: impl Into<SharedString>, theme: &Theme) -> Stateful<Div> {
    let hover = theme.chip_hover;
    focusable(id, theme)
        .role(Role::ComboBox)
        .h(px(DROPDOWN_HEIGHT))
        .min_w(px(DROPDOWN))
        .pl_4()
        .pr_2()
        .flex()
        .items_center()
        .justify_between()
        .gap_2()
        .rounded(px(8.0))
        .bg(theme.chip)
        .hover(move |style| style.bg(hover))
        .child(chosen.into())
        .child(Icon::ExpandMore.view(20.0, theme.text))
}

pub fn menu(
    entries: Vec<Stateful<Div>>,
    theme: &Theme,
    window: &Window,
    on_close: impl Fn(&mut Window, &mut App) + 'static,
) -> Div {
    let view = window.viewport_size();
    // Takes the click that closes the menu, so that it doesn't also press what is behind.
    let shield =
        div().id("menu-shield").occlude().w(view.width).h(view.height).on_any_mouse_down(move |_, window, cx| {
            cx.stop_propagation();
            window.prevent_default();
            on_close(window, cx);
        });
    let menu = div()
        .id("menu")
        .occlude()
        .mt_1()
        .min_w(px(DROPDOWN))
        .max_h(px(360.0))
        .overflow_y_scroll()
        .py_2()
        .rounded(px(12.0))
        .bg(theme.menu)
        .border_1()
        .border_color(theme.outline)
        .shadow_lg()
        .children(entries);
    let menu = fade_in(menu, "appear");
    div()
        .absolute()
        .top(px(DROPDOWN_HEIGHT))
        .child(deferred(anchored().position(point(px(0.0), px(0.0))).child(shield)).with_priority(SHIELD_LAYER))
        .child(deferred(anchored().snap_to_window_with_margin(px(8.0)).child(menu)).with_priority(MENU_LAYER))
}

pub fn menu_entry(index: usize, name: impl Into<SharedString>, is_chosen: bool, theme: &Theme) -> Stateful<Div> {
    let hover = theme.chip;
    div()
        .id(("menu-entry", index))
        .h(px(40.0))
        .pl_3()
        .pr_4()
        .flex()
        .items_center()
        .gap_3()
        .cursor_pointer()
        .hover(move |style| style.bg(hover))
        .child(div().size(px(20.0)).flex_none().when(is_chosen, |mark| mark.child(Icon::Check.view(20.0, theme.text))))
        .child(name.into())
}

pub fn slider(
    base: Stateful<Div>,
    fraction: f32,
    label: SharedString,
    is_dragged: bool,
    theme: &Theme,
    on_slide: impl Fn(Slide, &mut Window, &mut App) + 'static,
) -> Stateful<Div> {
    base.role(Role::Slider)
        .flex()
        .items_center()
        .gap_3()
        .px_2()
        .rounded(px(8.0))
        .child(
            div()
                .relative()
                .w(px(SLIDER))
                .h(px(32.0))
                .flex()
                .items_center()
                .child(
                    div()
                        .w_full()
                        .h(px(4.0))
                        .rounded_full()
                        .bg(theme.chip_hover)
                        .child(div().h_full().w(relative(fraction)).rounded_full().bg(theme.link)),
                )
                .child(
                    div()
                        .absolute()
                        .left(relative(fraction))
                        .ml(px(-THUMB / 2.0))
                        .size(px(THUMB))
                        .rounded_full()
                        .bg(theme.link),
                )
                .child(slide_area(is_dragged, false, on_slide)),
        )
        .child(div().min_w(px(44.0)).flex_none().whitespace_nowrap().text_right().child(label))
}

pub fn link(
    id: impl Into<ElementId>,
    text: impl Into<SharedString>,
    url: &'static str,
    theme: &Theme,
) -> Stateful<Div> {
    focusable(id, theme)
        .role(Role::Link)
        .flex()
        .items_center()
        .gap_1()
        .rounded(px(4.0))
        .text_color(theme.link)
        .hover(|style| style.underline())
        .child(text.into())
        .child(Icon::External.view(16.0, theme.link))
        .on_click(move |_: &ClickEvent, _, cx| open_in_browser(url, cx))
}

// Makes a control with a look of its own reachable with Tab. The ring is inside of it, so nothing moves. A click
// leaves the focus where it is, because the keys go on working for the page then.
pub fn reachable(control: Stateful<Div>, ring: Rgba) -> Stateful<Div> {
    let control = control.on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default());
    control.tab_index(0).focus_visible(move |style| {
        style.shadow(vec![BoxShadow {
            color: ring.into(),
            offset: Point::default(),
            blur_radius: px(0.0),
            spread_radius: px(2.0),
            inset: true,
            shows_backdrop: false,
        }])
    })
}

// The same for a line of text, with some room between it and the ring.
pub fn reachable_text(control: Stateful<Div>, ring: Rgba) -> Stateful<Div> {
    reachable(control, ring).px(px(TEXT_ROOM)).mx(px(-TEXT_ROOM)).rounded(px(4.0))
}

// The base of a control that can be reached with Tab.
pub fn focusable(id: impl Into<ElementId>, theme: &Theme) -> Stateful<Div> {
    let ring = theme.text;
    div()
        .id(id)
        .flex_none()
        .tab_index(0)
        .cursor_pointer()
        .border_2()
        .border_color(transparent_black())
        .focus_visible(move |style| style.border_color(ring))
}

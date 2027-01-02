use std::cell::Cell;
use std::rc::Rc;

use ferristube_backend::{Word, word};
use ferristube_text as text;
use ferristube_ui::icons::Icon;
use ferristube_ui::theme::Theme;
use gpui::prelude::*;
use gpui::{
    AnyElement, App, Context, FontWeight, Move, Pixels, ScrollHandle, SharedString, Window, canvas, div, moved, point,
    px, unread,
};

use crate::letters::Grows;
use crate::motion::{FALL, FALL_CURVE, RISE, RISE_CURVE, SHEET, Spring};
use crate::over::{Over, Pulled};
use crate::top_bar::icon_button;
use crate::touch::{Finger, Pull};
use crate::wide::{READ, margin};

// Measured on a drawing of YouTube's own: the handle's middle, and the title's.
const HANDLE: (f32, f32) = (36.0, 4.0);
const HANDLE_MIDDLE: f32 = 10.0;
const TITLE_TOP: f32 = 16.0;
const TITLE: f32 = 44.0;
const RADIUS: f32 = 12.0;
// Pulled down by this share of its height, or thrown this fast in pixels per second, it goes away.
const LET_GO: f32 = 0.25;
const THROW: f32 = 500.0;
// How much of its height it gives way to the back gesture.
const LEANS: f32 = 0.08;

// It's out of sight from here on, although the spring still counts.
pub const OUT: f32 = 0.002;

type AtTop = Rc<dyn Fn(&App) -> bool>;

// Comes up from below and covers a page. The page keeps it, and draws what is in it.
pub struct SlideUp {
    // 0 is out of sight, 1 is up.
    place: Spring,
    is_open: bool,
    finger: Finger,
    over: Over,
    // Where it was when a finger caught it.
    held: f32,
    height: Rc<Cell<Pixels>>,
}

impl SlideUp {
    pub fn new() -> Self {
        Self {
            place: Spring::at(0.0),
            is_open: false,
            finger: Finger::default(),
            over: Over::default(),
            held: 1.0,
            height: Rc::default(),
        }
    }

    pub fn open(&mut self, cx: &App) {
        self.is_open = true;
        self.place.glide(1.0, RISE, RISE_CURVE, cx);
    }

    pub fn close(&mut self, cx: &App) {
        self.is_open = false;
        self.place.glide(0.0, FALL, FALL_CURVE, cx);
    }

    pub fn is_open(&self) -> bool {
        self.is_open
    }

    // Also while it goes away.
    pub fn is_there(&self) -> bool {
        self.is_open || (self.place.is_running() && self.place.value() > OUT)
    }

    // Follows the back gesture, from 0 to 1.
    pub fn lean(&mut self, share: f32) {
        self.place = Spring::at(1.0 - LEANS * share);
    }

    fn pull(&mut self, way: Pixels) {
        self.place = Spring::at((self.held - way / self.height.get().max(px(1.0))).clamp(0.0, 1.0));
    }

    fn let_go(&mut self, speed: f32, cx: &App) {
        let is_thrown = speed.abs() > THROW;
        self.is_open = if is_thrown { speed < 0.0 } else { self.place.value() > 1.0 - LET_GO };
        let speed = -speed / f32::from(self.height.get()).max(1.0);
        self.place.throw(if self.is_open { 1.0 } else { 0.0 }, speed, SHEET, cx);
    }

    fn on_pull(&mut self, pull: Pull, cx: &App) {
        match pull {
            Pull::Down | Pull::Tap(_) | Pull::Lost => {}
            Pull::Start(_) => self.held = self.place.value(),
            Pull::Move(way) => self.pull(way.y),
            Pull::End { speed, .. } => self.let_go(speed.y, cx),
        }
    }

    fn on_over(&mut self, pulled: Pulled, cx: &App) {
        self.held = 1.0;
        match pulled {
            Pulled::Move(way) => self.pull(way),
            Pulled::End { speed } => self.let_go(speed, cx),
        }
    }

    // How much of its height shows, from 0 to 1.
    pub fn shown(&self) -> f32 {
        self.place.value().max(0.0)
    }

    // `of` finds it in the page. `is_at_top` says whether what is in it can't go down any further, as a finger pulls the
    // whole of it then.
    pub fn view<T: 'static>(
        &self,
        title: SharedString,
        body: AnyElement,
        is_at_top: impl Fn(&App) -> bool + 'static,
        of: fn(&mut T) -> &mut Self,
        window: &Window,
        cx: &Context<T>,
    ) -> Option<AnyElement> {
        self.view_in(title, None, body, Rc::new(is_at_top), of, true, window, cx)
    }

    // `on_back` is for a second page in it.
    #[expect(clippy::too_many_arguments, reason = "each caller has its own of all of them")]
    pub fn view_with<T: 'static>(
        &self,
        title: SharedString,
        on_back: Option<fn(&mut T, &mut Context<T>)>,
        body: AnyElement,
        is_at_top: AtTop,
        of: fn(&mut T) -> &mut Self,
        window: &Window,
        cx: &Context<T>,
    ) -> Option<AnyElement> {
        self.view_in(title, on_back, body, is_at_top, of, false, window, cx)
    }

    #[expect(clippy::too_many_arguments, reason = "each caller has its own of all of them")]
    fn view_in<T: 'static>(
        &self,
        title: SharedString,
        on_back: Option<fn(&mut T, &mut Context<T>)>,
        body: AnyElement,
        is_at_top: AtTop,
        of: fn(&mut T) -> &mut Self,
        is_wide: bool,
        window: &Window,
        cx: &Context<T>,
    ) -> Option<AnyElement> {
        if !self.is_there() {
            return None;
        }
        let shown = self.place.follow(window).clamp(0.0, 1.0);
        let theme = cx.global::<Theme>();
        let (puller, over) = (cx.weak_entity(), cx.weak_entity());
        let (width, height) = HANDLE;
        let handle = div()
            .absolute()
            .top(px(HANDLE_MIDDLE - height / 2.0))
            .left_0()
            .w_full()
            .flex()
            .justify_center()
            .child(div().w(px(width)).h(px(height)).rounded_full().bg(theme.outline));
        let header = div()
            .relative()
            .flex_none()
            .tall(TITLE_TOP + TITLE)
            .pt(px(TITLE_TOP))
            .pl(px(12.0))
            .flex()
            .items_center()
            .child(handle)
            .child(self.finger.area(move |pull, window, cx| {
                let _ = puller.update(cx, |page, cx| {
                    of(page).on_pull(pull, cx);
                    follow(pull.is_moving(), window, cx);
                });
            }))
            .children(on_back.map(|on_back| {
                let button =
                    icon_button("panel-back", Icon::Back, text::common::BACK.get(), 24.0, theme).occlude().ml(px(-8.0));
                button.on_click(cx.listener(move |page, _, _, cx| on_back(page, cx)))
            }))
            .child(div().flex_1().min_w_0().truncate().text_size(px(18.0)).font_weight(FontWeight::BOLD).child(title))
            .child(icon_button("panel-close", Icon::Close, word(Word::Close, cx), 24.0, theme).occlude().on_click(
                cx.listener(move |page, _, _, cx| {
                    of(page).close(cx);
                    cx.notify();
                }),
            ));
        let area = self.over.area(
            move |cx| is_at_top(cx),
            move |pulled, window, cx| {
                let _ = over.update(cx, |page, cx| {
                    of(page).on_over(pulled, cx);
                    follow(matches!(pulled, Pulled::Move(_)), window, cx);
                });
            },
        );
        // Only where it covers a whole page. In a part of one, it has as much room as that.
        let known = self.height.clone();
        let side = if is_wide { margin(READ, window) } else { px(0.0) };
        let panel = div()
            .size_full()
            .occlude()
            .rounded_t(px(RADIUS))
            .bg(theme.background)
            .flex()
            .flex_col()
            .child(header)
            .child(div().relative().flex_1().min_h_0().px(side).child(body).child(area));
        let whole = if known.get() > px(0.0) { known.get() } else { window.viewport_size().height };
        let below = Move { shift: point(px(0.0), whole * (1.0 - shown)), ..Move::default() };
        Some(
            div()
                .absolute()
                .inset_0()
                .overflow_hidden()
                .child(
                    canvas(move |bounds, _, _| known.set(bounds.size.height), |_, (), _, _| {}).absolute().size_full(),
                )
                .child(div().absolute().inset_0().child(unread(moved(panel, below), !self.is_open)))
                .into_any_element(),
        )
    }
}

// Under a finger only the place changes. Once it's gone, the page can have something to do as well.
pub fn follow<T: 'static>(is_moving: bool, window: &Window, cx: &mut Context<T>) {
    if is_moving {
        window.redraw_view(cx.entity_id());
    } else {
        cx.notify();
    }
}

// For what scrolls with a handle.
pub fn is_up(scroll: &ScrollHandle) -> impl Fn(&App) -> bool + 'static {
    let scroll = scroll.clone();
    move |_| scroll.offset().y >= px(0.0)
}

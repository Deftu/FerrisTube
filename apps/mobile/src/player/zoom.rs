use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

use ferristube_text as text;
use ferristube_ui::theme::{black, white};
use gpui::prelude::*;
use gpui::{
    Bounds, Context, Div, FontWeight, Pixels, Point, Role, SharedString, Size, Stateful, Task, Window, div, point, px,
};

use super::Player;
use super::page::picture_in;
use crate::letters::Grows;
use crate::press::Touchable;
use crate::touch::{Pinch, pinch_area};

// Guessed.
const MOST: f32 = 5.0;
// Closer to its own size, the picture goes back to it.
const LEAST: f32 = 1.08;
const STAYS: Duration = Duration::from_millis(1200);

// The video under two fingers.
pub struct Zoom {
    // How many times as large as it would be.
    pub scale: f32,
    // Of the picture's middle, from the middle of its place.
    pub away: Point<Pixels>,
    is_held: Rc<Cell<bool>>,
    last: Point<Pixels>,
    // Where it was when one finger began to move it.
    pub from: Point<Pixels>,
    label: SharedString,
    hide: Option<Task<()>>,
}

impl Default for Zoom {
    fn default() -> Self {
        Self {
            scale: 1.0,
            away: Point::default(),
            is_held: Rc::default(),
            last: Point::default(),
            from: Point::default(),
            label: SharedString::default(),
            hide: None,
        }
    }
}

impl Zoom {
    pub fn is_on(&self) -> bool {
        self.scale > 1.0
    }

    // Its edges never come further in than those of its place.
    fn keep_within(&mut self, place: Size<Pixels>, picture: Size<Pixels>) {
        let most = |place: Pixels, picture: Pixels| ((picture * self.scale - place) / 2.0).max(px(0.0));
        let (x, y) = (most(place.width, picture.width), most(place.height, picture.height));
        self.away = point(self.away.x.clamp(-x, x), self.away.y.clamp(-y, y));
    }
}

pub fn enlarged(area: Bounds<Pixels>, scale: f32, away: Point<Pixels>) -> Bounds<Pixels> {
    Bounds::centered_at(area.center() + away, area.size.map(|side| side * scale))
}

impl Player {
    pub(super) fn zoom_area(&self, cx: &Context<Self>) -> impl IntoElement + use<> {
        let this = cx.weak_entity();
        pinch_area(&self.zoom.is_held, move |pinch, window, cx| {
            let _ = this.update(cx, |this, cx| this.on_pinch(pinch, window, cx));
        })
    }

    fn sizes(&self, window: &Window) -> Option<(Bounds<Pixels>, Size<Pixels>)> {
        let place = self.place.whole(self.space(window));
        let picture = picture_in(place, &self.picture()?.playback.stats());
        Some((place, picture.size))
    }

    fn on_pinch(&mut self, pinch: Pinch, window: &Window, cx: &mut Context<Self>) {
        let Some((place, picture)) = self.sizes(window).filter(|_| self.place.is_whole()) else { return };
        if self.is_sphere() {
            return self.pinch_view(pinch, window, cx);
        }
        self.controls_until = None;
        match pinch {
            Pinch::Start(middle) => {
                self.zoom.hide = None;
                self.zoom.last = middle - place.center();
            }
            Pinch::Move(middle, times) => {
                let middle = middle - place.center();
                let scale = (self.zoom.scale * times).clamp(1.0, MOST);
                let grown = scale / self.zoom.scale;
                // What is under the fingers stays under them.
                self.zoom.away = middle + (self.zoom.away - self.zoom.last) * grown;
                self.zoom.last = middle;
                self.zoom.scale = scale;
                self.zoom.keep_within(place.size, picture);
                self.tell_zoom();
            }
            Pinch::End => {
                if self.zoom.scale < LEAST {
                    self.zoom = Zoom::default();
                }
                self.want_sharper(window, cx);
                self.hide_zoom_label(cx);
            }
        }
        cx.notify();
    }

    fn tell_zoom(&mut self) {
        let label = format!("{:.1}x", self.zoom.scale);
        if self.zoom.label != label {
            self.zoom.label = label.into();
        }
    }

    // One finger on an enlarged picture moves it.
    pub(super) fn move_zoomed(&mut self, way: Point<Pixels>, window: &Window) {
        let Some((place, picture)) = self.sizes(window) else { return };
        self.zoom.away = self.zoom.from + way;
        self.zoom.keep_within(place.size, picture);
    }

    pub(super) fn stop_zoom(&mut self) {
        self.zoom = Zoom::default();
    }

    fn hide_zoom_label(&mut self, cx: &mut Context<Self>) {
        self.zoom.hide = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(STAYS).await;
            let _ = this.update(cx, |this, cx| {
                this.zoom.label = SharedString::default();
                cx.notify();
            });
        }));
    }

    // With the controls, a tap on it leads back to the picture's own size.
    pub(super) fn render_zoom(&self, top: Pixels, opacity: f32, cx: &Context<Self>) -> Option<Div> {
        let is_offered = opacity > 0.0 && self.zoom.is_on();
        if self.zoom.label.is_empty() && !is_offered {
            return None;
        }
        let pill = || {
            div()
                .tall(32.0)
                .px_4()
                .flex()
                .items_center()
                .rounded_full()
                .bg(black(0.6))
                .text_size(px(14.0))
                .font_weight(FontWeight::MEDIUM)
        };
        // The controls have a row of buttons there.
        let below = px(if is_offered { 52.0 } else { 12.0 });
        let row = div().absolute().top(top + below).left_0().right_0().flex().justify_center();
        if !is_offered {
            return Some(row.child(pill().child(self.zoom.label.clone())));
        }
        let button: Stateful<Div> = pill()
            .id("zoom-off")
            .role(Role::Button)
            .aria_label(text::player::ORIGINAL_SIZE.get())
            .occlude()
            .lights_up_in(white(1.0))
            .on_click(cx.listener(|this, _, _, cx| {
                this.stop_zoom();
                cx.notify();
            }))
            .child(text::player::ORIGINAL_SIZE.get());
        Some(row.opacity(opacity).child(button))
    }
}

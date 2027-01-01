use std::rc::Rc;
use std::time::{Duration, Instant};

use ferristube_backend::{Word, word};
use ferristube_ui::icons::Icon;
use ferristube_ui::motion::Presence;
use ferristube_ui::theme::{black, white};
use gpui::prelude::*;
use gpui::{Context, ObjectFit, Pixels, Point, Role, SharedString, Size, Task, Window, div, img, point, px, size};

use crate::press::Touchable;
use crate::strip::{SETTLE, Strip};
use crate::top_bar::TOP_BAR;
use crate::touch::{Finger, Pull};

// All guessed.
const OPEN: Duration = Duration::from_millis(200);
const CLOSE: Duration = Duration::from_millis(150);
const SECOND_TAP: Duration = Duration::from_millis(300);
const ZOOM: f32 = 2.5;
// In pixels per second. A faster finger decides by its direction alone.
const THROW: f32 = 350.0;
// Of the screen's width, for a slower one.
const FAR: f32 = 0.4;
// Pulled this far up or down, the picture goes away.
const LET_GO: f32 = 100.0;

// Pictures across the whole screen, one beside the other.
pub struct Viewer {
    pictures: Rc<[SharedString]>,
    at: usize,
    strip: Strip,
    finger: Finger,
    pull: Way,
    // How far a finger has pulled the picture up or down.
    pulled: Pixels,
    // Where the middle of an enlarged picture is, from the middle of the screen.
    zoomed: Option<Point<Pixels>>,
    // That middle when the finger came down.
    held: Point<Pixels>,
    tapped: Option<Instant>,
    presence: Presence,
    settle: Option<Task<()>>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Way {
    Unknown,
    Across,
    Down,
}

impl Viewer {
    pub fn new() -> Self {
        Self {
            pictures: Rc::default(),
            at: 0,
            strip: Strip::new(),
            finger: Finger::default(),
            pull: Way::Unknown,
            pulled: px(0.0),
            zoomed: None,
            held: Point::default(),
            tapped: None,
            presence: Presence::hidden().lasting(OPEN, CLOSE),
            settle: None,
        }
    }

    pub fn is_open(&self) -> bool {
        self.presence.is_shown()
    }

    pub fn open(&mut self, pictures: Rc<[SharedString]>, at: usize, cx: &mut Context<Self>) {
        *self = Self { pictures, at, ..Self::new() };
        self.strip.put(self.place());
        self.presence.set(true);
        cx.notify();
    }

    pub fn close(&mut self, cx: &mut Context<Self>) {
        self.presence.set(false);
        cx.notify();
    }

    #[expect(clippy::cast_precision_loss, reason = "a post has few pictures")]
    fn place(&self) -> f32 {
        self.at as f32
    }

    fn on_pull(&mut self, pull: Pull, window: &Window, cx: &mut Context<Self>) {
        let space = window.viewport_size();
        match pull {
            Pull::Down => {
                self.pull = Way::Unknown;
                self.held = self.zoomed.unwrap_or_default();
                self.strip.hold();
                self.settle = None;
            }
            Pull::Start(_) => {}
            Pull::Move(way) if self.zoomed.is_some() => self.zoomed = Some(within(self.held + way, space)),
            Pull::Move(way) => {
                if self.pull == Way::Unknown {
                    self.pull = if way.x.abs() > way.y.abs() { Way::Across } else { Way::Down };
                }
                if self.pull == Way::Down {
                    self.pulled = way.y;
                } else {
                    let last = self.pictures.len().saturating_sub(1);
                    let (first, last) = (self.at.saturating_sub(1), (self.at + 1).min(last));
                    #[expect(clippy::cast_precision_loss, reason = "a post has few pictures")]
                    self.strip.drag(way.x / space.width, first as f32, last as f32);
                }
            }
            Pull::Tap(_) => {
                let is_second = self.tapped.take().is_some_and(|since| since.elapsed() < SECOND_TAP);
                if is_second {
                    self.zoomed = if self.zoomed.is_some() { None } else { Some(Point::default()) };
                } else {
                    self.tapped = Some(Instant::now());
                }
                self.glide(self.at, 0.0, cx);
            }
            Pull::Lost => self.glide(self.at, 0.0, cx),
            Pull::End { .. } if self.zoomed.is_some() => self.glide(self.at, 0.0, cx),
            Pull::End { speed, .. } if self.pull == Way::Down => {
                if self.pulled.abs() > px(LET_GO) || speed.y.abs() > 2.0 * THROW {
                    self.close(cx);
                } else {
                    self.pulled = px(0.0);
                    self.glide(self.at, 0.0, cx);
                }
            }
            Pull::End { speed, .. } => {
                let away = self.strip.value() - self.place();
                let is_next = if speed.x.abs() > THROW { speed.x < 0.0 && away > 0.0 } else { away > FAR };
                let is_previous = if speed.x.abs() > THROW { speed.x > 0.0 && away < 0.0 } else { away < -FAR };
                let to = match (is_next, is_previous) {
                    (true, _) => (self.at + 1).min(self.pictures.len().saturating_sub(1)),
                    (_, true) => self.at.saturating_sub(1),
                    _ => self.at,
                };
                self.glide(to, -speed.x / f32::from(space.width), cx);
            }
        }
        cx.notify();
    }

    fn glide(&mut self, to: usize, speed: f32, cx: &mut Context<Self>) {
        self.at = to;
        let place = self.place();
        if cx.reduce_motion() {
            return self.strip.put(place);
        }
        self.strip.let_go(place, speed);
        self.settle = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(SETTLE).await;
            let _ = this.update(cx, |this, cx| {
                this.strip.put(this.place());
                cx.notify();
            });
        }));
    }
}

// An edge of an enlarged picture never comes further in than the middle.
fn within(middle: Point<Pixels>, space: Size<Pixels>) -> Point<Pixels> {
    let most = space.map(|side| side * (ZOOM - 1.0) / 2.0);
    point(middle.x.clamp(-most.width, most.width), middle.y.clamp(-most.height, most.height))
}

impl Render for Viewer {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let page = div().absolute().inset_0();
        let Some(look) = self.presence.look(cx) else { return page };
        look.follow(window);
        if self.strip.is_moving() && !self.strip.is_held() {
            window.request_animation_frame();
        }
        let space = window.viewport_size();
        let value = self.strip.value();
        let pictures = self.pictures.iter().enumerate().filter_map(|(index, picture)| {
            #[expect(clippy::cast_precision_loss, reason = "a post has few pictures")]
            let away = index as f32 - value;
            if away.abs() >= 1.0 {
                return None;
            }
            let zoomed = self.zoomed.filter(|_| index == self.at);
            let scale = if zoomed.is_some() { ZOOM } else { 1.0 };
            let shown = size(space.width * scale, space.height * scale);
            let middle =
                zoomed.unwrap_or_default() + point(space.width * (away + 0.5), space.height / 2.0 + self.pulled);
            Some(
                div()
                    .absolute()
                    .left(middle.x - shown.width / 2.0)
                    .top(middle.y - shown.height / 2.0)
                    .w(shown.width)
                    .h(shown.height)
                    .child(img(picture.clone()).size_full().object_fit(ObjectFit::Contain)),
            )
        });
        let gone = (self.pulled.abs() / px(4.0 * LET_GO)).min(0.6);
        let this = cx.weak_entity();
        let close = div()
            .id("close-picture")
            .role(Role::Button)
            .aria_label(word(Word::Close, cx))
            .absolute()
            .top(window.insets().safe_area.top)
            .right(window.insets().safe_area.right)
            .size(px(TOP_BAR))
            .occlude()
            .flex()
            .items_center()
            .justify_center()
            .rounded_full()
            .bg(black(0.4))
            .lights_up_in(white(1.0))
            .on_click(cx.listener(|this, _, _, cx| this.close(cx)))
            .child(Icon::Close.view(24.0, white(1.0)));
        page.child(
            div()
                .id("viewer")
                .absolute()
                .inset_0()
                .occlude()
                .overflow_hidden()
                .opacity(look.value)
                .bg(black(1.0 - gone))
                .child(self.finger.area(move |pull, window, cx| {
                    let _ = this.update(cx, |this, cx| this.on_pull(pull, window, cx));
                }))
                .children(pictures)
                .child(close),
        )
    }
}

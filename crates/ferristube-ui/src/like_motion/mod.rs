mod files;
mod strips;

use std::cell::RefCell;
use std::rc::{Rc, Weak};
use std::sync::Arc;
use std::time::Duration;

use ferristube_backend::Backend;
use ferristube_innertube::LikeAnimation;
use futures::StreamExt;
use futures::channel::mpsc::unbounded;
use futures::future::{Either, select};
use gpui::prelude::*;
use gpui::{
    AnyElement, App, Bounds, Change, Corners, EntityId, Film, Pixels, RenderImage, SharedString, Window, canvas,
    changing, div, point, px, size,
};

pub use self::files::LikeAnimations;
use self::files::Ready;
use self::strips::{COLUMNS, PICTURES, Plan};
use crate::motion::paced;
use crate::theme::Theme;

// How long somebody may wait for the first picture after a press. Then the thumb jumps as usual.
const PATIENCE: Duration = Duration::from_millis(150);
// The icon comes in below the last picture for this long, and then the picture goes for as long.
const FADE: Duration = Duration::from_millis(120);

// The animation that YouTube has for a like on videos about this topic.
#[derive(Default)]
pub struct LikeMotion {
    light: Option<SharedString>,
    dark: Option<SharedString>,
    playing: Option<Rc<Playing>>,
}

// What a like plays, from its press on.
#[derive(Default)]
struct Playing(RefCell<Stage>);

#[derive(Default)]
enum Stage {
    #[default]
    Pressed,
    // Its first pictures are being drawn.
    Begun,
    Running(Running),
    Over,
}

struct Running {
    since: Duration,
    each: Duration,
    count: u32,
    strips: Vec<Strip>,
}

struct Strip {
    image: Arc<RenderImage>,
    count: u32,
}

impl Running {
    fn ends(&self) -> Duration {
        self.since + self.each * self.count
    }
}

// The pictures of a like while they play.
pub struct LikeFilm {
    playing: Rc<Playing>,
    ready: Arc<Ready>,
}

pub fn is_dark(theme: &Theme) -> bool {
    theme.background.r < 0.5
}

impl LikeMotion {
    pub fn new(found: Option<LikeAnimation>) -> Self {
        let (light, dark) = found.map_or((None, None), |found| (found.light, found.dark));
        Self { light: light.map(Into::into), dark: dark.map(Into::into), playing: None }
    }

    // With every press of the button.
    pub fn press(&mut self, is_liked: bool, cx: &App) {
        self.playing = (is_liked && !cx.reduce_motion()).then(Rc::default);
    }

    // Nothing unless it plays. Belongs in every render, as it also loads what a press will need.
    pub fn film(&self, is_on_dark: bool, cx: &App) -> Option<LikeFilm> {
        if cx.reduce_motion() {
            return None;
        }
        let address = if is_on_dark { &self.dark } else { &self.light };
        let ready = LikeAnimations::get(address.as_ref()?, cx);
        let playing = self.playing.clone()?;
        let Some(ready) = ready else {
            // It would come too late for this press.
            if matches!(*playing.0.borrow(), Stage::Pressed) {
                playing.0.replace(Stage::Over);
            }
            return None;
        };
        let is_over = matches!(*playing.0.borrow(), Stage::Over);
        (!is_over).then_some(LikeFilm { playing, ready })
    }
}

impl LikeFilm {
    // In the place of an icon of this size: the one from before the press until it runs, and the other one at its end.
    pub fn view(self, size: f32, before: impl IntoElement, after: impl IntoElement) -> AnyElement {
        let below = match &*self.playing.0.borrow() {
            Stage::Running(running) => {
                let lasts = paced(FADE);
                let since = running.ends().saturating_sub(lasts);
                let comes = Change { since, lasts, opacity: (0.0, 1.0), ..Change::default() };
                changing(after, Some(comes)).into_any_element()
            }
            _ => before.into_any_element(),
        };
        let pictures = canvas(|_, _, _| {}, move |bounds, (), window, cx| self.paint(bounds, window, cx));
        div()
            .relative()
            .flex_none()
            .size(px(size))
            .child(below)
            .child(pictures.absolute().top_0().left_0().size_full())
            .into_any_element()
    }

    fn paint(&self, icon: Bounds<Pixels>, window: &mut Window, cx: &mut App) {
        let ready = &self.ready;
        let side = icon.size.width * ready.side;
        let corner = icon.origin + point(icon.size.width * ready.left, icon.size.height * ready.top);
        let is_new = matches!(*self.playing.0.borrow(), Stage::Pressed);
        if is_new {
            self.playing.0.replace(Stage::Begun);
            let pixels = f32::from(side) * window.scale_factor();
            play(&self.playing, ready.clone(), pixels.round() as u32, window.current_view(), cx);
        }
        let stage = self.playing.0.borrow();
        let Stage::Running(running) = &*stage else { return };
        let mut before = 0;
        for (index, strip) in running.strips.iter().enumerate() {
            let is_last = before + strip.count >= running.count;
            let film = Film {
                columns: COLUMNS,
                count: strip.count,
                since: running.since + running.each * before,
                each: running.each,
                // The next ones may be late.
                holds: index + 1 == running.strips.len(),
            };
            before += strip.count;
            let goes = Change { since: running.ends(), lasts: paced(FADE), opacity: (1.0, 0.0), ..Change::default() };
            let change = Change { film: Some(film), ..if is_last { goes } else { Change::default() } };
            let rows = strip.count.div_ceil(COLUMNS);
            let whole = Bounds::new(corner, size(side * COLUMNS as f32, side * rows as f32));
            let shown = Bounds::new(corner, size(side, side));
            let painted = window.with_change(change, |window| {
                window.paint_image(shown, whole, Corners::default(), strip.image.clone(), 0, false)
            });
            if let Err(error) = painted {
                log::debug!("a part of a like's animation wasn't drawn: {error:#}");
            }
        }
    }
}

fn play(playing: &Rc<Playing>, ready: Arc<Ready>, side: u32, view: EntityId, cx: &App) {
    let plan = Plan::new(&ready.animation, side);
    let (count, each) = (plan.count, paced(plan.each));
    let (sender, mut strips) = unbounded();
    let drawn = cx.global::<Backend>().run_blocking(move || plan.draw(&ready.animation, &sender));
    let playing = Rc::downgrade(playing);
    cx.spawn(async move |cx| {
        let mut images = Vec::new();
        let first = select(strips.next(), cx.background_executor().timer(PATIENCE)).await;
        let mut next = match first {
            Either::Left((strip, _)) => strip,
            Either::Right(_) => None,
        };
        let mut shown = 0;
        // Nobody holds it any more once the like was taken back or its page is gone.
        while let (Some(image), Some(playing)) = (next, playing.upgrade()) {
            let strip = Strip { image: image.clone(), count: PICTURES.min(count - shown) };
            shown += strip.count;
            images.push(image);
            cx.update(|cx| {
                playing.add(strip, (each, count), cx);
                cx.notify(view);
            });
            drop(playing);
            next = strips.next().await;
        }
        drop(strips);
        let left = if shown == count { cx.update(|cx| time_left(&playing, cx)) } else { Duration::ZERO };
        cx.background_executor().timer(left).await;
        cx.update(|cx| {
            if let Some(playing) = playing.upgrade() {
                playing.0.replace(Stage::Over);
                cx.notify(view);
            }
            for image in images {
                cx.drop_image(image, None);
            }
        });
        if let Err(error) = drawn.await {
            log::warn!("a like's animation ended early: {error:#}");
        }
    })
    .detach();
}

fn time_left(playing: &Weak<Playing>, cx: &App) -> Duration {
    let Some(playing) = playing.upgrade() else { return Duration::ZERO };
    match &*playing.0.borrow() {
        Stage::Running(running) => (running.ends() + paced(FADE)).saturating_sub(cx.animation_clock()),
        _ => Duration::ZERO,
    }
}

impl Playing {
    fn add(&self, strip: Strip, (each, count): (Duration, u32), cx: &App) {
        let mut stage = self.0.borrow_mut();
        if let Stage::Running(running) = &mut *stage {
            running.strips.push(strip);
        } else {
            *stage = Stage::Running(Running { since: cx.animation_clock(), each, count, strips: vec![strip] });
        }
    }
}

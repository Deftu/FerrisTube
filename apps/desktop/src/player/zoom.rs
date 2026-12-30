use std::cell::Cell;
use std::mem::take;
use std::rc::Rc;
use std::time::Duration;

use ferristube_gpui_sys::{Curtain, LastFrame, display_on_screen, place_on_screen, request_present};
use gpui::prelude::*;
use gpui::{
    AnyElement, App, Bounds, ContentMask, Corners, DevicePixels, Global, Hsla, Pixels, Point, Size, Task, Window,
    canvas, deferred, fill, point, px,
};

use crate::motion::{APPEAR, FILL, Transition};
use crate::settings::Settings;
use crate::theme::{Theme, black};

// Of the way there, when what lies over the video starts to show.
const CONTROLS_FROM: f32 = 0.7;
const CONTROLS_TIME: Duration = Duration::from_millis(100);
// Turning round close to an end still takes this much of the whole time.
const LEAST: f32 = 0.3;
// A window that isn't on screen draws nothing, so it can't end the animation itself.
const TOO_LATE: Duration = Duration::from_secs(1);
// Windows rounds the corners of a window that isn't maximized.
const WINDOW_RADIUS: f32 = 8.0;

type Change = Box<dyn FnOnce(&mut Window, &mut App)>;

// Where a player is, and what cuts it off.
#[derive(Clone, Copy, Debug)]
pub struct Spot {
    pub player: Bounds<Pixels>,
    pub picture: Bounds<Pixels>,
    clip: Bounds<Pixels>,
    radius: Pixels,
    pub picture_radius: Pixels,
    // How much of the light around the picture shows here.
    pub glow: f32,
    // Whether it's black around the picture. Otherwise, the page shows there.
    pub is_black: bool,
    // Whether there can be such a light at all, here or at the other end.
    pub can_glow: bool,
    // Not while another video loads.
    pub has_video: bool,
}

// Grows the video from its place on the page to the whole display, and back.
#[derive(Default)]
pub struct Zoom {
    // Written by the player before anything is painted.
    spot: Rc<Cell<Option<Spot>>>,
    flight: Option<Flight>,
    look: Option<Look>,
    // Where the window was before it filled the display, and how round its corners were.
    old_place: Option<(Bounds<DevicePixels>, Pixels)>,
    end: Option<Task<()>>,
}

impl Global for Zoom {}

// The window fills the display while the video moves, in both directions. It only changes its size at the small end,
// behind a curtain that shows the same.
struct Flight {
    step: Step,
    wants_full: bool,
    // What the page does along with it.
    change: Option<Change>,
    curtain: Curtain,
    // Whether the frame that comes next goes into the page's picture instead of on the screen.
    is_copying: bool,
    duration: Duration,
    page: Page,
    // The place on that page.
    near: Option<Spot>,
    // Where it leaves from. On the way there, it's where the player is now.
    far: Option<Spot>,
    // 0 is the place on the page, 1 the whole display.
    value: Transition,
    controls: Transition,
    pace: Pace,
    // Whether the window was told to show its content itself again.
    is_uncovered: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Step {
    // Until the curtain shows what the window does.
    Covering,
    // Until the window fills the display.
    Growing,
    // The page is drawn as it's going to be, but not on the screen.
    Drawing,
    Drawn,
    Moving,
    // Until the window has its old size.
    Shrinking,
    Landing,
    // Something else has switched the window.
    Ending,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Pace {
    New,
    // The first frame can take long, so the time only counts after it.
    Shown,
    Going,
}

// The window as it is on the desktop while it doesn't fill the display.
#[derive(Clone)]
struct Page {
    picture: Option<Rc<LastFrame>>,
    // The picture then has neither the page's background nor the player, so that a light fits in between.
    is_see_through: bool,
    size: Size<DevicePixels>,
    bounds: Bounds<Pixels>,
    radius: Pixels,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Scene {
    Growing,
    Shrinking,
    Landed,
}

// One frame of it.
#[derive(Clone, Copy)]
pub struct Look {
    scene: Scene,
    page: Bounds<Pixels>,
    near: Spot,
    far: Option<Spot>,
    value: f32,
    controls: f32,
}

// The video on its way, for what goes along with it.
pub struct Moving {
    look: Look,
    live: Rc<Cell<Option<Spot>>>,
}

impl Spot {
    pub fn new(player: Bounds<Pixels>, picture: Bounds<Pixels>, radius: Pixels, window: &Window) -> Self {
        let picture_radius = if picture == player { radius } else { px(0.0) };
        let clip = window.content_mask().bounds;
        Self {
            player,
            picture,
            clip,
            radius,
            picture_radius,
            glow: 0.0,
            is_black: true,
            can_glow: false,
            has_video: true,
        }
    }

    fn paint_black(window: &mut Window, spot: Self) {
        window.paint_quad(fill(spot.player, black(1.0)).corner_radii(spot.radius));
    }

    fn moved(self, by: Point<Pixels>) -> Self {
        let [player, picture, clip] =
            [self.player, self.picture, self.clip].map(|area| Bounds::new(area.origin + by, area.size));
        Self { player, picture, clip, ..self }
    }

    fn towards(self, to: Self, at: f32) -> Self {
        Self {
            player: area_between(self.player, to.player, at),
            picture: area_between(self.picture, to.picture, at),
            clip: area_between(self.clip, to.clip, at),
            radius: between(self.radius, to.radius, at),
            picture_radius: between(self.picture_radius, to.picture_radius, at),
            glow: self.glow + (to.glow - self.glow) * at,
            ..self
        }
    }
}

fn between(from: Pixels, to: Pixels, at: f32) -> Pixels {
    from + (to - from) * at
}

fn area_between(from: Bounds<Pixels>, to: Bounds<Pixels>, at: f32) -> Bounds<Pixels> {
    let corner = |from: Point<Pixels>, to: Point<Pixels>| point(between(from.x, to.x, at), between(from.y, to.y, at));
    Bounds::from_corners(corner(from.origin, to.origin), corner(from.bottom_right(), to.bottom_right()))
}

impl Zoom {
    // Switches full screen on or off, for whoever has a player on screen.
    pub fn toggle(window: &mut Window, cx: &mut App) {
        Self::toggle_with(window, cx, None);
    }

    // `change` is what the page does along with it, which nobody sees before the video moves.
    pub fn toggle_with(window: &mut Window, cx: &mut App, change: Option<Change>) {
        if let Some(flight) = &mut cx.default_global::<Self>().flight {
            flight.wants_full = !flight.wants_full;
            flight.change = change.or(flight.change.take());
            return;
        }
        let settings = cx.global::<Settings>();
        let is_wanted = settings.animates_full_screen && !cx.reduce_motion();
        let duration = settings.full_screen_time();
        let flight = is_wanted.then(|| cx.default_global::<Self>().start(duration, window)).flatten();
        let Some(mut flight) = flight else {
            if let Some(change) = change {
                window.defer(cx, change);
            }
            window.toggle_fullscreen();
            return;
        };
        flight.change = change;
        let handle = window.window_handle();
        let end = cx.spawn(async move |cx| {
            cx.background_executor().timer(duration * 4 + TOO_LATE).await;
            let _ = handle.update(cx, |_, window, cx| Self::finish(window, cx));
        });
        let zoom = cx.default_global::<Self>();
        (zoom.flight, zoom.end) = (Some(flight), Some(end));
        request_present(window);
        window.on_next_frame(Self::tick);
    }

    fn start(&mut self, duration: Duration, window: &Window) -> Option<Flight> {
        let is_full = window.is_fullscreen();
        let spot = self.spot.get()?;
        let (place, radius) = if is_full {
            self.old_place?
        } else {
            (place_on_screen(window)?, px(if window.is_maximized() { 0.0 } else { WINDOW_RADIUS }))
        };
        let display = display_on_screen(window)?;
        let curtain = Curtain::over(window)
            .inspect_err(|error| log::error!("full screen switches without its animation: {error:#}"))
            .ok()?;
        let offset = place.origin - display.origin;
        let scale = window.scale_factor();
        let mut page = Page {
            picture: None,
            is_see_through: spot.can_glow,
            size: place.size,
            bounds: Bounds::new(offset, place.size).map(|side| px(side.0 as f32 / scale)),
            radius,
        };
        if is_full {
            curtain.take(Point::default());
        } else {
            self.old_place = Some((place, radius));
            if !page.is_see_through {
                page.picture = LastFrame::of_next(window).map(Rc::new);
            }
            curtain.take(offset);
        }
        Some(Flight {
            step: if is_full { Step::Drawing } else { Step::Covering },
            wants_full: !is_full,
            change: None,
            curtain,
            is_copying: false,
            duration,
            page,
            near: None,
            far: is_full.then_some(spot),
            value: Transition::at(if is_full { 1.0 } else { 0.0 }),
            controls: Transition::at(0.0),
            pace: Pace::New,
            is_uncovered: false,
        })
    }

    // Before every frame, while there is a flight.
    fn tick(window: &mut Window, cx: &mut App) {
        let zoom = cx.default_global::<Self>();
        let spot = zoom.spot.get();
        let Some(flight) = &mut zoom.flight else { return };
        if take(&mut flight.is_copying) {
            window.pretend_size(None);
            flight.near = spot.map(|spot| spot.moved(flight.page.bounds.origin));
        }
        let is_full = window.is_fullscreen();
        let mut change = None;
        match flight.step {
            Step::Covering if flight.curtain.has_failed() => {
                window.toggle_fullscreen();
                Self::finish(window, cx);
                return;
            }
            Step::Covering if flight.curtain.is_settled() => {
                flight.near = spot.map(|spot| spot.moved(flight.page.bounds.origin));
                flight.step = Step::Growing;
                if flight.page.is_see_through {
                    flight.copy_page(window);
                }
                window.toggle_fullscreen();
            }
            Step::Growing if is_full => {
                change = flight.change.take();
                flight.curtain.take(Point::default());
                flight.step = Step::Moving;
            }
            Step::Drawing => {
                change = flight.change.take();
                flight.copy_page(window);
                flight.step = Step::Drawn;
            }
            Step::Drawn => flight.step = Step::Moving,
            Step::Moving if !is_full => {
                flight.wants_full = false;
                flight.curtain.give_back();
                flight.step = Step::Ending;
            }
            Step::Moving if flight.has_landed() => {
                if flight.curtain.is_settled() {
                    window.toggle_fullscreen();
                    flight.step = Step::Shrinking;
                } else if flight.curtain.has_failed() {
                    window.toggle_fullscreen();
                    Self::finish(window, cx);
                    return;
                }
            }
            Step::Moving if flight.has_filled() => {
                if !flight.is_uncovered {
                    flight.curtain.give_back();
                    flight.is_uncovered = true;
                } else if flight.curtain.is_settled() || flight.curtain.has_failed() {
                    Self::finish(window, cx);
                    return;
                }
            }
            Step::Moving => change = flight.steer(spot),
            Step::Shrinking if !is_full => {
                flight.curtain.give_back();
                flight.step = Step::Landing;
            }
            Step::Landing if flight.has_controls() => {
                Self::finish(window, cx);
                return;
            }
            Step::Landing if flight.curtain.is_settled() => {
                let time = flight.duration.mul_f32(1.0 - CONTROLS_FROM).min(CONTROLS_TIME);
                flight.controls.go_in(1.0, time, APPEAR);
            }
            Step::Ending if flight.curtain.is_settled() || flight.curtain.has_failed() => {
                Self::finish(window, cx);
                return;
            }
            Step::Covering | Step::Growing | Step::Shrinking | Step::Landing | Step::Ending => {}
        }
        zoom.look = flight.look();
        if zoom.look.is_some() || flight.step == Step::Ending {
            window.refresh();
        } else {
            request_present(window);
        }
        window.on_next_frame(Self::tick);
        if let Some(change) = change {
            change(window, cx);
        }
    }

    // Also when it was interrupted. The window has its content back once it draws again.
    fn finish(window: &mut Window, cx: &mut App) {
        let zoom = cx.default_global::<Self>();
        (zoom.look, zoom.end) = (None, None);
        let Some(flight) = zoom.flight.take() else { return };
        window.pretend_size(None);
        let is_wrong =
            matches!(flight.step, Step::Landing | Step::Moving) && flight.wants_full != window.is_fullscreen();
        if is_wrong {
            Self::toggle_with(window, cx, flight.change);
        } else if let Some(change) = flight.change {
            change(window, cx);
        }
    }

    // Nothing while the video stays where it is.
    pub fn look(cx: &App) -> Option<Look> {
        cx.try_global::<Self>()?.look
    }

    // Whether this frame only becomes a picture of the page, without its background and the player.
    pub fn is_copying(cx: &App) -> bool {
        let flight = cx.try_global::<Self>().and_then(|zoom| zoom.flight.as_ref());
        flight.is_some_and(|flight| flight.is_copying && flight.page.is_see_through)
    }

    // Nothing while the video is in its place on the page.
    pub fn moving(cx: &App) -> Option<Moving> {
        let zoom = cx.try_global::<Self>()?;
        let look = zoom.look.filter(|look| look.is_full())?;
        Some(Moving { look, live: zoom.spot.clone() })
    }

    // Where the player on screen writes its place.
    pub fn spot(cx: &mut App) -> Rc<Cell<Option<Spot>>> {
        match cx.try_global::<Self>() {
            Some(zoom) => zoom.spot.clone(),
            None => cx.default_global::<Self>().spot.clone(),
        }
    }

    // What is behind the video: the page, which turns into `cover`, and the desktop around it.
    pub fn backdrop(cover: Hsla, cx: &App) -> Option<AnyElement> {
        let zoom = cx.try_global::<Self>()?;
        let look = zoom.look?;
        let page = zoom.flight.as_ref()?.page.clone();
        let spot = zoom.spot.clone();
        if !look.is_full() {
            // The player comes in with its controls, and it's black around the picture before that.
            let has_glow = look.near.glow > 0.0 && spot.get().is_some_and(|live| live.has_video);
            return (!has_glow).then(|| Self::black_player(look, spot));
        }
        let background = cx.global::<Theme>().background;
        let backdrop = canvas(
            |_, _, _| (),
            move |_, (), window, _| {
                if page.is_see_through {
                    window.paint_quad(fill(page.bounds, background).corner_radii(page.radius));
                } else if let Some(picture) = &page.picture {
                    picture.paint(window, page.bounds, Corners::all(page.radius));
                    // A Short doesn't cover its old place all the way.
                    window.with_content_mask(Some(ContentMask { bounds: look.near.clip }), |window| {
                        window.paint_quad(fill(look.near.player, cover).corner_radii(look.near.radius));
                    });
                }
                let view = Bounds { origin: Point::default(), size: window.viewport_size() };
                window.paint_quad(fill(view, cover.opacity(look.value)));
                if let Some(live) = spot.get().filter(|live| look.is_black(*live)) {
                    look.paint(live, window, Spot::paint_black);
                }
            },
        );
        Some(backdrop.absolute().size_0().into_any_element())
    }

    fn black_player(look: Look, spot: Rc<Cell<Option<Spot>>>) -> AnyElement {
        let player = canvas(
            |_, _, _| (),
            move |_, (), window, _| {
                if let Some(live) = spot.get() {
                    look.paint(live, window, Spot::paint_black);
                }
            },
        );
        player.absolute().size_0().into_any_element()
    }

    // What is on the page, which goes over a light around the video. Nothing if the backdrop has it.
    pub fn page_on_top(cx: &App) -> Option<AnyElement> {
        let Moving { look, live } = Self::moving(cx)?;
        let page = cx.try_global::<Self>()?.flight.as_ref()?.page.clone();
        let picture = page.picture.filter(|_| page.is_see_through && look.value < 1.0)?;
        let page = canvas(
            |_, _, _| (),
            move |_, (), window, _| {
                let Some(live) = live.get() else { return };
                let spot = look.spot(live);
                let hole = if look.is_black(live) { spot.player.intersect(&spot.clip) } else { Bounds::default() };
                let hole = (hole, spot.radius);
                picture.paint_over(window, page.bounds, Corners::all(page.radius), hole, 1.0 - look.value);
            },
        );
        Some(page.absolute().size_0().into_any_element())
    }
}

impl Flight {
    // Draws the page as it's going to be, or as it was, but not on the screen.
    fn copy_page(&mut self, window: &mut Window) {
        let (size, scale) = (self.page.size, window.scale_factor());
        window.pretend_size(Some(size.map(|side| px(side.0 as f32 / scale))));
        let picture = if self.page.is_see_through {
            LastFrame::see_through(window, size)
        } else {
            LastFrame::instead_of_next(window, size)
        };
        self.page.picture = picture.map(Rc::new);
        self.is_copying = true;
    }

    fn has_landed(&self) -> bool {
        !self.wants_full && self.pace == Pace::Going && self.value.target() == 0.0 && !self.value.is_running()
    }

    fn has_filled(&self) -> bool {
        self.wants_full && self.pace == Pace::Going && self.value.target() == 1.0 && self.has_controls()
    }

    fn has_controls(&self) -> bool {
        self.controls.target() == 1.0 && !self.controls.is_running()
    }

    // One step of the video's way. It may have to turn round.
    fn steer(&mut self, live: Option<Spot>) -> Option<Change> {
        if self.pace == Pace::New {
            self.pace = Pace::Shown;
            return None;
        }
        let to = if self.wants_full { 1.0 } else { 0.0 };
        let is_turning = self.pace == Pace::Going && self.value.target() != to;
        let mut change = None;
        if is_turning {
            self.controls = Transition::at(0.0);
            self.curtain.take(Point::default());
            self.is_uncovered = false;
            if self.wants_full {
                (self.far, change) = (None, self.change.take());
            } else {
                self.far = live;
                if self.change.is_some() {
                    // The video goes to another place on another page.
                    (self.value, self.pace) = (Transition::at(self.value.value()), Pace::New);
                    self.step = Step::Drawing;
                    return None;
                }
            }
        }
        if is_turning || self.pace == Pace::Shown {
            self.pace = Pace::Going;
            let way = (to - self.value.value()).abs().max(LEAST);
            self.value.go_in(to, self.duration.mul_f32(way), FILL);
        }
        if self.wants_full && self.value.time() >= CONTROLS_FROM {
            self.controls.go_in(1.0, self.duration.mul_f32(1.0 - CONTROLS_FROM), APPEAR);
        }
        change
    }

    fn look(&self) -> Option<Look> {
        let scene = match self.step {
            Step::Moving | Step::Shrinking if self.wants_full || self.far.is_none() => Scene::Growing,
            Step::Moving | Step::Shrinking => Scene::Shrinking,
            Step::Landing => Scene::Landed,
            _ => return None,
        };
        let controls = if scene == Scene::Shrinking { 0.0 } else { self.controls.value() };
        Some(Look {
            scene,
            page: self.page.bounds,
            near: self.near?,
            far: self.far,
            value: self.value.value(),
            controls,
        })
    }
}

impl Look {
    // Whether the window fills the display, and the video doesn't yet, or not any more.
    pub fn is_full(self) -> bool {
        self.scene != Scene::Landed
    }

    // How much of what lies over the video shows. In full screen, that goes for the whole page.
    pub fn controls(self) -> f32 {
        self.controls
    }

    pub fn player_opacity(self) -> f32 {
        if self.is_full() { 1.0 } else { self.controls }
    }

    // On its way back, nothing but the video is left of the page.
    pub fn is_leaving(self) -> bool {
        self.scene == Scene::Shrinking
    }

    // Whether the player's own place cuts the video off. Once the controls show, it's nearly there and goes below them.
    pub fn is_above_page(self) -> bool {
        self.is_leaving() || (self.scene == Scene::Growing && self.controls == 0.0)
    }

    fn is_black(self, live: Spot) -> bool {
        self.near.is_black || !live.has_video
    }

    fn spot(self, live: Spot) -> Spot {
        match self.scene {
            Scene::Landed => live,
            _ => self.near.towards(self.far.unwrap_or(live), self.value),
        }
    }

    // The video in its place in this frame. `live` is where the page has it.
    pub fn paint(self, live: Spot, window: &mut Window, paint: impl FnOnce(&mut Window, Spot)) {
        let spot = self.spot(live);
        window.with_content_mask(Some(ContentMask { bounds: spot.clip }), |window| paint(window, spot));
    }

    // The same, wherever the player is on the page and whatever cuts it off there.
    pub fn paint_above_page<F>(self, paint: Option<F>, cx: &mut App) -> AnyElement
    where
        F: FnOnce(&mut Window, Spot) + 'static,
    {
        let spot = Zoom::spot(cx);
        let video = canvas(
            |_, _, _| (),
            move |_, (), window, _| {
                if let Some((live, paint)) = spot.get().zip(paint) {
                    self.paint(live, window, paint);
                }
            },
        );
        deferred(video.absolute().size_0()).into_any_element()
    }
}

impl Moving {
    // Only cut off by the edge of the page, which opens up to the whole display.
    pub fn paint(&self, window: &mut Window, paint: impl FnOnce(&mut Window, Spot)) {
        let Some(live) = self.live.get() else { return };
        let view = Bounds { origin: Point::default(), size: window.viewport_size() };
        let bounds = area_between(self.look.page, view, self.look.value);
        window.with_content_mask(Some(ContentMask { bounds }), |window| paint(window, self.look.spot(live)));
    }
}

use std::cell::Cell;
use std::rc::Rc;
use std::time::{Duration, Instant};

use ferristube_ambient::{Ambient, INFO};
use ferristube_gpui_sys::{Glow, paint_glow};
use gpui::prelude::*;
use gpui::{AnyElement, App, Bounds, ContentMask, Context, Pixels, Window, canvas, fill, point, px};

use super::theater::is_theater;
use super::view::{CORNER_RADIUS, PlayerView};
use super::zoom::Zoom;
use crate::extensions::{Extensions, is_on};
use crate::icons::Icon;
use crate::settings::Settings;
use crate::theme::{Theme, black};
use crate::watch_page::TOP_BAR;

// A video that plays brings a new picture before this, and the glow moves on with it.
const NEXT_PICTURE: Duration = Duration::from_millis(60);
const FADE_STEP: Duration = Duration::from_millis(30);

pub struct GlowState {
    // Written before anything is painted, because the glow is painted before the player.
    pub place: Rc<Cell<Option<Place>>>,
    pub changed_at: Instant,
    drawn_at: Instant,
}

#[derive(Clone, Copy)]
pub struct Place {
    pub player: Bounds<Pixels>,
    pub picture: Bounds<Pixels>,
}

impl Default for GlowState {
    fn default() -> Self {
        let now = Instant::now();
        Self { place: Rc::default(), changed_at: now, drawn_at: now }
    }
}

impl GlowState {
    pub fn on_picture(&mut self) {
        self.changed_at = Instant::now();
        self.drawn_at = self.changed_at;
    }

    // Whether the glow still follows the last picture, which nothing else redraws the window for.
    pub fn is_fading(&self, cx: &App) -> bool {
        let settles = |ambient: Ambient| self.changed_at.elapsed() < fade_time(&ambient) * 2;
        cx.global::<Extensions>().ambient().is_some_and(settles)
    }

    pub fn takes_step(&mut self, cx: &App) -> bool {
        let is_due = self.changed_at.elapsed() > NEXT_PICTURE && self.drawn_at.elapsed() > FADE_STEP;
        let takes_step = is_due && self.is_fading(cx);
        if takes_step {
            self.drawn_at = Instant::now();
        }
        takes_step
    }
}

impl PlayerView {
    // Nothing if no glow shows around the player as it is now.
    pub fn ambient(&self, window: &Window, cx: &App) -> Option<Ambient> {
        self.screen()?;
        self.ambient_here(window, cx)
    }

    // The same for any video.
    pub(super) fn ambient_here(&self, window: &Window, cx: &App) -> Option<Ambient> {
        let ambient = cx.global::<Extensions>().ambient().filter(|_| !self.is_small())?;
        let is_shown_here = if window.is_fullscreen() {
            ambient.in_full_screen
        } else if is_theater(cx) {
            ambient.in_theater
        } else {
            ambient.in_default_view
        };
        let is_wanted = is_shown_here && (ambient.in_light_theme || !is_light(cx));
        is_wanted.then_some(ambient)
    }

    // Has to be painted before the player and everything else on the page.
    pub fn render_glow(&self, window: &Window, cx: &App) -> Option<AnyElement> {
        if Zoom::is_copying(cx) {
            return None;
        }
        // On its way, the light belongs to a place on the page and to the whole display, which can differ in having one.
        let moving = Zoom::moving(cx);
        let ambient = match moving {
            Some(_) => cx.global::<Extensions>().ambient()?,
            None => self.ambient(window, cx)?,
        };
        let screen = self.screen()?.clone();
        let place = self.glow.place.clone();
        let filter = self.filter();
        let is_square = window.is_fullscreen() || is_theater(cx);
        let radius = px(if is_square { 0.0 } else { CORNER_RADIUS });
        // What the glow doesn't reach stays black behind the controls, which are white. Nothing shows through a player.
        let is_seen_through = cx.global::<Theme>().see_through > 0.0;
        let has_backdrop = moving.is_none() && (window.is_fullscreen() || is_light(cx) || is_seen_through);
        let page_top = if window.is_fullscreen() { 0.0 } else { TOP_BAR };
        let glow = Glow {
            spread: ambient.spread,
            edge: ambient.edge,
            fade_start: ambient.fade_start,
            fade_curve: ambient.fade_curve,
            blur: ambient.blur,
            fade_time: fade_time(&ambient),
            covers_black_bars: ambient.fills_bars,
            brightness: ambient.brightness,
            contrast: ambient.contrast,
            saturation: ambient.saturation,
            opacity: 1.0,
        };
        let glow = canvas(
            |_, _, _| (),
            move |_, (), window, _| {
                let stats = screen.playback.stats();
                if stats.width == 0 || stats.height == 0 {
                    return;
                }
                let mut aspect = stats.width as f32 / stats.height as f32;
                let mut glow = glow;
                if stats.is_sphere {
                    let Some(Place { picture, .. }) = place.get() else { return };
                    aspect = picture.size.width / picture.size.height.max(px(1.0));
                    // Something dark at the edge is a part of the picture here.
                    glow.covers_black_bars = false;
                }
                if let Some(moving) = moving {
                    return moving.paint(window, |window, spot| {
                        let glow = Glow { opacity: spot.glow, ..glow };
                        paint_glow(window, spot.picture, aspect, &glow, filter, screen);
                    });
                }
                let Some(place) = place.get() else { return };
                if has_backdrop {
                    let page = Bounds::from_corners(point(px(0.0), px(page_top)), window.viewport_size().into());
                    window.with_content_mask(Some(ContentMask { bounds: page }), |window| {
                        window.paint_quad(fill(place.player, black(1.0)).corner_radii(radius));
                    });
                }
                paint_glow(window, place.picture, aspect, &glow, filter, screen);
            },
        );
        Some(glow.absolute().size_0().into_any_element())
    }

    pub(super) fn has_ambient_light(cx: &App) -> bool {
        is_on(&INFO, &cx.global::<Settings>().extensions)
    }

    pub(super) fn toggle_ambient_light(&mut self, cx: &mut Context<Self>) {
        let was_on = Self::has_ambient_light(cx);
        Extensions::change(&INFO, |choices| choices.is_on = Some(!was_on), cx);
        self.save_settings(cx);
        self.wake(cx);
    }

    pub(super) fn toggle_ambient_light_by_key(&mut self, cx: &mut Context<Self>) {
        self.toggle_ambient_light(cx);
        let state = if Self::has_ambient_light(cx) { "On" } else { "Off" };
        self.feedback.show(Icon::AmbientLight, Some(state.into()));
    }
}

fn fade_time(ambient: &Ambient) -> Duration {
    Duration::from_secs_f32(ambient.fade_time)
}

pub(super) fn is_light(cx: &App) -> bool {
    cx.global::<Theme>().background.r > 0.5
}

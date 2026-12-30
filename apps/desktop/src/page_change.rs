use std::sync::Arc;

use ferristube_backend::Screen;
use ferristube_gpui_sys::paint_video;
use gpui::prelude::*;
use gpui::{
    AnyElement, App, Bounds, Corners, Div, ImageSource, ObjectFit, Pixels, Window, canvas, div, img, point, px,
};

use crate::cards::RADIUS;
use crate::motion::{Entrance, FILL};
use crate::player::{Zoom, picture_in};
use crate::theme::black;
use crate::watch_page::TOP_BAR;

// Of its way, when a picture starts to turn into the player that it has nearly become.
const FADES_FROM: f32 = 0.6;

// How the page that was just opened comes in.
#[derive(Default)]
pub struct PageChange {
    fade: Entrance,
    flight: Option<Flight>,
}

// Something from the last page that goes to its place on this one.
struct Flight {
    what: Flying,
    from: Bounds<Pixels>,
    way: Entrance,
}

enum Flying {
    // The video goes on playing on its way between a page and the corner.
    Player,
    Picture(CardPicture),
}

// What was on the card that somebody opened, and where.
pub struct CardPicture {
    pub shown: Shown,
    pub place: Bounds<Pixels>,
}

pub enum Shown {
    Image(ImageSource),
    // The last picture of a video that was playing on the card.
    Video(Arc<Screen>),
}

impl PageChange {
    pub fn fade(&mut self) {
        self.fade = Entrance::now();
    }

    // Returns false if it isn't all in view, because then it would come out from under the top bar.
    pub fn fly_player(&mut self, cx: &mut App) -> bool {
        let from = Zoom::spot(cx).take().map(|spot| spot.player).filter(|from| from.top() >= px(TOP_BAR));
        self.flight = from.map(|from| Flight { what: Flying::Player, from, way: Entrance::along(FILL) });
        self.flight.is_some()
    }

    pub fn fly_picture(&mut self, picture: CardPicture, cx: &mut App) {
        // The place from before the page changed is none for this one.
        Zoom::spot(cx).take();
        let from = picture.place;
        self.flight = Some(Flight { what: Flying::Picture(picture), from, way: Entrance::along(FILL) });
    }

    // For another page, which nothing from the last one is on its way to.
    pub fn land(&mut self) {
        self.flight = None;
    }

    // The animation into full screen has the video then.
    pub fn stop(&mut self) {
        *self = Self::default();
    }

    pub fn opacity(&self, window: &Window, cx: &App) -> f32 {
        self.fade.follow(window, cx)
    }

    // Where the video is on its way to `to`, or nothing if it's in its place. It waits until that place is known.
    pub fn player(&mut self, to: Option<Bounds<Pixels>>, window: &Window, cx: &App) -> Option<Bounds<Pixels>> {
        let flight = self.flight.as_ref().filter(|flight| matches!(flight.what, Flying::Player))?;
        let at = flight.way.follow(window, cx);
        if at >= 1.0 {
            self.flight = None;
            return None;
        }
        Some(to.map_or(flight.from, |to| between(flight.from, to, at)))
    }

    // Belongs into something that starts below the top bar and cuts it off there.
    pub fn picture(&mut self, window: &Window, cx: &mut App) -> Option<Div> {
        let flight = self.flight.as_ref()?;
        let Flying::Picture(picture) = &flight.what else { return None };
        let at = flight.way.follow(window, cx);
        if at >= 1.0 {
            self.flight = None;
            return None;
        }
        let spot = Zoom::spot(cx).get();
        if spot.is_some_and(|spot| spot.has_video) {
            self.flight = None;
            return None;
        }
        let to = spot.map_or(flight.from, |spot| spot.player);
        let place = between(flight.from, to, at);
        let shown = match &picture.shown {
            Shown::Image(source) => {
                img(source.clone()).size_full().rounded(px(RADIUS)).object_fit(ObjectFit::Cover).into_any_element()
            }
            Shown::Video(screen) => last_picture(screen.clone()),
        };
        // Into the black of a player that loads. A video can't be made see-through.
        let shade = ((at - FADES_FROM) / (1.0 - FADES_FROM)).max(0.0);
        Some(
            div()
                .absolute()
                .left(place.left())
                .top(place.top() - px(TOP_BAR))
                .w(place.size.width)
                .h(place.size.height)
                .child(shown)
                .child(div().absolute().inset_0().rounded(px(RADIUS)).bg(black(shade))),
        )
    }
}

fn last_picture(screen: Arc<Screen>) -> AnyElement {
    let picture = canvas(
        |_, _, _| (),
        move |bounds, (), window, _| {
            let stats = screen.playback.stats();
            paint_video(window, picture_in(bounds, &stats), Corners::all(px(RADIUS)), screen);
        },
    );
    picture.size_full().into_any_element()
}

fn between(from: Bounds<Pixels>, to: Bounds<Pixels>, at: f32) -> Bounds<Pixels> {
    let part = |from: Pixels, to: Pixels| from + (to - from) * at;
    Bounds::from_corners(
        point(part(from.left(), to.left()), part(from.top(), to.top())),
        point(part(from.right(), to.right()), part(from.bottom(), to.bottom())),
    )
}

mod buttons;
mod preview;
mod rest;
mod trailer;

use std::cell::{Cell, RefCell};
use std::mem::take;
use std::rc::Rc;
use std::time::Instant;

use anyhow::Error;
use gpui::prelude::*;
use gpui::{
    App, Bounds, Context, DispatchPhase, Div, Entity, EventEmitter, Global, Hitbox, HitboxBehavior, ImageSource,
    MouseExitEvent, MouseMoveEvent, Pixels, Point, ScrollEvent, SharedString, Stateful, Subscription, Window, canvas,
    div,
};

use self::buttons::Labels;
use self::preview::Previews;
use self::rest::{Fault, Rest, is_refused_stream};
pub use self::trailer::TrailerPlayer;
use crate::card_state::CardState;
use crate::navigation::PageEvent;
use crate::page_change::{CardPicture, Shown};
use crate::player::PlayerView;
use crate::queue::Queue;
use crate::settings::Settings;

// What shows on the picture of the one card under the mouse.
pub struct CardHover {
    card: Option<Rc<CardState>>,
    // Where the card was drawn last. It has scrolled away once that changes.
    origin: Option<Point<Pixels>>,
    // Where the mouse counts as on the card.
    hitbox: Option<Hitbox>,
    labels: Labels,
    previews: Previews,
    rest: Rest,
    // Another window came to the front while a preview played, or was about to.
    is_interrupted: bool,
    // Where the card's picture is.
    picture: Rc<Cell<Option<Bounds<Pixels>>>>,
    player: Entity<PlayerView>,
    queue: Entity<Queue>,
    _subscriptions: [Subscription; 3],
}

struct Handle {
    hover: Entity<CardHover>,
    // What the card's picture shows without a preview.
    image: RefCell<Option<ImageSource>>,
}

impl Global for Handle {}

impl EventEmitter<PageEvent> for CardHover {}

impl CardHover {
    pub fn start(player: Entity<PlayerView>, queue: Entity<Queue>, window: &mut Window, cx: &mut App) -> Entity<Self> {
        let hover = cx.new(|cx| Self {
            card: None,
            origin: None,
            hitbox: None,
            labels: Labels::default(),
            previews: Previews::default(),
            rest: Rest::default(),
            is_interrupted: false,
            picture: Rc::default(),
            _subscriptions: [
                cx.observe(&player, |this: &mut Self, player, cx| {
                    let player = player.read(cx);
                    if player.is_running() {
                        let answered = player.answered_at();
                        if answered.is_some() {
                            this.rest.on_played(answered);
                        }
                        this.stop_preview(cx);
                    }
                }),
                cx.observe_global::<Settings>(|this, cx| {
                    if !cx.global::<Settings>().plays_on_hover {
                        this.stop_preview(cx);
                    }
                }),
                cx.observe_window_activation(window, |this, window, cx| {
                    if !window.is_window_active() {
                        this.is_interrupted |= this.has_preview();
                        this.stop_preview(cx);
                    } else if take(&mut this.is_interrupted)
                        && this.is_under_mouse(window)
                        && let Some(video_id) = this.video_id().cloned()
                    {
                        this.wait_for_preview(video_id, window, cx);
                    }
                }),
            ],
            player,
            queue,
        });
        cx.set_global(Handle { hover: hover.clone(), image: RefCell::default() });
        hover
    }

    fn enter(card: &Rc<CardState>, plays: bool, window: &Window, cx: &mut App) {
        let hover = cx.global::<Handle>().hover.clone();
        hover.update(cx, |this, cx| {
            this.leave(cx);
            card.is_hovered.set(true);
            if let Some(video) = &card.video {
                card.is_queued.set(this.queue.read(cx).has(&video.video_id));
                if plays && card.can_play {
                    this.wait_for_preview(video.video_id.clone(), window, cx);
                }
            }
            this.card = Some(card.clone());
            this.origin = None;
            this.hitbox = None;
            this.picture.set(None);
            this.labels = Labels::default();
            cx.notify();
        });
    }

    pub fn leave(&mut self, cx: &mut Context<Self>) {
        if let Some(card) = self.card.take() {
            card.is_hovered.set(false);
            self.is_interrupted = false;
            self.stop_preview(cx);
            cx.notify();
        }
    }

    // For when someone else is signed in.
    pub fn forget(&mut self, cx: &mut Context<Self>) {
        self.leave(cx);
        self.previews.forget();
    }

    // Where a click on the card goes on with the video.
    pub fn position(card: &CardState, cx: &App) -> f64 {
        if !card.is_hovered.get() {
            return 0.0;
        }
        cx.global::<Handle>().hover.read(cx).preview_position().unwrap_or(0.0)
    }

    // What the card under the mouse shows, if it leads to this video.
    pub fn card_picture(&self, video_id: &str, cx: &App) -> Option<CardPicture> {
        let place = self.picture.get().filter(|_| self.video_id().is_some_and(|id| id == video_id))?;
        let shown = match self.preview_screen() {
            Some(screen) => Shown::Video(screen),
            None => Shown::Image(cx.global::<Handle>().image.borrow().clone()?),
        };
        Some(CardPicture { shown, place })
    }

    fn player(cx: &App) -> Entity<PlayerView> {
        cx.global::<Handle>().hover.read(cx).player.clone()
    }

    fn is_resting(cx: &App) -> bool {
        cx.global::<Handle>().hover.read(cx).rest.is_on()
    }

    // `asked` is when YouTube was asked for the video.
    fn report_failure(video_id: &SharedString, error: &Error, asked: Instant, cx: &mut App) {
        cx.global::<Handle>().hover.clone().update(cx, |this, _| match Fault::of(error) {
            Fault::Everything => this.rest.begin(asked),
            Fault::Unclear => this.rest.on_break(video_id, asked),
            Fault::Connection | Fault::Video => {}
        });
    }

    // One that has already played had good addresses, and then something else has changed.
    fn report_break(video_id: &SharedString, error: &str, has_played: bool, started: Instant, cx: &mut App) {
        let is_refused = !has_played && is_refused_stream(error);
        cx.global::<Handle>().hover.clone().update(cx, |this, _| {
            if is_refused { this.rest.begin(started) } else { this.rest.on_break(video_id, started) }
        });
    }

    fn report_played(answered: Option<Instant>, cx: &mut App) {
        cx.global::<Handle>().hover.clone().update(cx, |this, _| this.rest.on_played(answered));
    }

    // Also in a frame that only shows the card again from a cached view, which doesn't paint it.
    fn is_under_mouse(&self, window: &Window) -> bool {
        self.hitbox.as_ref().is_some_and(|hitbox| hitbox.should_handle_scroll(window))
    }

    fn video_id(&self) -> Option<&SharedString> {
        Some(&self.card.as_ref()?.video.as_ref()?.video_id)
    }
}

// Lets the card know about the mouse. `plays` says whether its video may play there.
pub fn hovering<T: 'static>(frame: Stateful<Div>, card: &Rc<CardState>, plays: bool, cx: &Context<T>) -> Stateful<Div> {
    if card.video.is_none() {
        return frame;
    }
    if card.is_hovered.get() {
        return frame.child(watch(cx.global::<Handle>().hover.clone()));
    }
    let card = card.clone();
    frame.on_mouse_move(cx.listener(move |_, event: &MouseMoveEvent, window, cx| {
        if event.pressed_button.is_none() && !card.is_hovered.get() {
            CardHover::enter(&card, plays, window, cx);
            cx.notify();
        }
    }))
}

// Belongs on the card's picture, which shows `image`.
pub fn hover_layer(card: &CardState, image: Option<&ImageSource>, cx: &App) -> Option<Entity<CardHover>> {
    if !card.is_hovered.get() {
        return None;
    }
    let handle = cx.global::<Handle>();
    *handle.image.borrow_mut() = image.cloned();
    Some(handle.hover.clone())
}

// Notices that the mouse isn't on the card any more.
fn watch(hover: Entity<CardHover>) -> impl IntoElement {
    canvas(
        |bounds, window, _| window.insert_hitbox(bounds, HitboxBehavior::Normal),
        move |bounds, hitbox, window, cx| {
            let has_moved = hover.update(cx, |this, _| {
                this.hitbox = Some(hitbox.clone());
                this.origin.replace(bounds.origin).is_some_and(|origin| origin != bounds.origin)
            });
            if has_moved {
                let hover = hover.clone();
                window.defer(cx, move |_, cx| hover.update(cx, CardHover::leave));
            }
            let moved = hover.clone();
            window.on_mouse_event(move |_: &MouseMoveEvent, phase, window, cx| {
                if phase == DispatchPhase::Capture && !hitbox.is_hovered(window) {
                    moved.update(cx, CardHover::leave);
                }
            });
            let exited = hover.clone();
            window.on_mouse_event(move |_: &MouseExitEvent, phase, _, cx| {
                if phase == DispatchPhase::Capture {
                    exited.update(cx, CardHover::leave);
                }
            });
            window.on_mouse_event(move |_: &ScrollEvent, phase, _, cx| {
                if phase == DispatchPhase::Capture {
                    hover.update(cx, CardHover::leave);
                }
            });
        },
    )
    .absolute()
    .inset_0()
}

impl Render for CardHover {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let picture = self.picture.clone();
        let place = canvas(move |bounds, _, _| picture.set(Some(bounds)), |_, (), _, _| ());
        let layer = div().absolute().inset_0().child(place.absolute().inset_0());
        let Some(card) = self.card.clone() else { return layer };
        self.follow_preview(window, cx);
        layer.children(self.render_preview(cx)).child(self.render_buttons(&card, window, cx))
    }
}

use std::cell::RefCell;
use std::rc::Rc;
use std::time::{Duration, Instant};

use ferristube_backend::{Word, word};
use ferristube_phone_sys::{Haptic, haptic};
use ferristube_text as text;
use ferristube_ui::icons::Icon;
use ferristube_ui::motion::{APPEAR, Transition};
use ferristube_ui::theme::{black, white};
use ferristube_ui::{Film, FilmPicture};
use gpui::prelude::*;
use gpui::{ClickEvent, Context, Div, Edges, FontWeight, Pixels, Point, Role, canvas, div, px};

use super::Player;
use super::controls::{BUTTON, GLASS, PLAY, PLAY_ICON, layout};
use crate::letters::{Grows, beside};
use crate::press::Touchable;
use crate::touch::{Finger, Pull, SLOP};

// Of the pictures. In full screen, they fit between the bar and the edge of the screen.
const TALL: f32 = 60.0;
const BELOW_BAR: f32 = 6.0;
// Measured on a clip of YouTube's from 2022. How fast it goes away again is guessed.
const OPENS: Duration = Duration::from_millis(330);
const CLOSES: Duration = Duration::from_millis(200);
// The dark is there after this much of the time.
const DIMS: f32 = 0.67;
const DIM: f32 = 0.35;
// A finger that seeks has to go up by this much, and by no more than that to the side meanwhile. An ordinary one drifts
// up slowly while it goes along the bar. Guessed.
const RISE: Pixels = px(56.0);
const ASIDE: Pixels = px(24.0);
// The same finger leads back once it's this close to where it began to rise.
const RETURN: Pixels = px(20.0);
// Seeking on every move would never show a picture.
const SCRUB: Duration = Duration::from_millis(150);
const CURSOR: f32 = 2.0;
const TIME: f32 = 24.0;
const OVER_BAR: f32 = 28.0;
const MOST_TIME: f32 = 280.0;
const CANCEL: f32 = 36.0;

pub struct Precise {
    open: Option<Open>,
    shown: Transition,
    // Where the finger on the bar was before it began to rise.
    foot: Point<Pixels>,
    pub pictures: Rc<RefCell<Vec<FilmPicture>>>,
    finger: Finger,
}

struct Open {
    // Where the video was before, and whether it played.
    from: f64,
    resumes: bool,
    time: f64,
    // Where it was when the finger that is down began to move it.
    held: f64,
    // Set while the finger that opened it is still down: how far along the bar it was then.
    along: Option<Pixels>,
    sought: f64,
    sought_at: Instant,
}

impl Default for Precise {
    fn default() -> Self {
        Self {
            open: None,
            shown: Transition::at(0.0),
            foot: Point::default(),
            pictures: Rc::default(),
            finger: Finger::default(),
        }
    }
}

impl Precise {
    pub fn stop(&mut self) {
        self.open = None;
        self.shown = Transition::at(0.0);
        self.pictures.borrow_mut().clear();
    }

    pub fn shown(&self) -> f32 {
        self.shown.value()
    }

    pub fn value(&self) -> &Transition {
        &self.shown
    }

    pub fn begin(&mut self) {
        self.foot = Point::default();
    }

    // Whether the finger went straight up. `is_back` is where letting go takes the seeking back.
    fn rises(&mut self, way: Point<Pixels>, is_back: bool) -> bool {
        if is_back || (way.x - self.foot.x).abs() > ASIDE || way.y > self.foot.y {
            self.foot = way;
        }
        self.foot.y - way.y > RISE
    }

    fn show(&mut self, is_shown: bool, cx: &Context<Player>) {
        let to = f32::from(u8::from(is_shown));
        if cx.reduce_motion() {
            self.shown = Transition::at(to);
        } else {
            self.shown.go(to, if is_shown { OPENS } else { CLOSES }, APPEAR);
        }
    }
}

impl Player {
    pub fn is_precise(&self) -> bool {
        self.precise.open.is_some()
    }

    // Nothing for a video without pictures.
    pub(super) fn film(&self) -> Option<Film> {
        Film::new(self.content.as_ref()?.found.storyboard.as_ref()?, TALL)
    }

    // The bar makes room for the pictures on the page. In full screen, they have some below it.
    pub(super) fn film_below_bar(&self) -> Pixels {
        px(TALL * self.precise.shown())
    }

    // How much more there is above and below the usual place of the bar where the system may not take a finger.
    pub(super) fn reach_of_film(&self) -> (f32, f32) {
        match (self.is_precise(), self.is_full()) {
            (false, _) => (0.0, 0.0),
            (true, false) => (TALL, 0.0),
            (true, true) => (0.0, TALL),
        }
    }

    // For a finger that seeks on the bar.
    pub(super) fn follow_rise(&mut self, way: Point<Pixels>, cx: &mut Context<Self>) {
        if !self.precise.rises(way, self.is_back) || self.film().is_none() {
            return;
        }
        let Some((time, content)) = self.sought.zip(self.content.as_ref()) else { return };
        let resumes = self.is_playing();
        content.screen.playback.pause();
        self.precise.open = Some(Open {
            from: self.bar_from,
            resumes,
            time,
            held: time,
            along: Some(way.x),
            sought: self.bar_from,
            sought_at: Instant::now(),
        });
        self.precise.show(true, cx);
        self.show_replays(false, cx);
        haptic(Haptic::Tick);
        self.scrub(true);
        self.wake(cx);
    }

    // The video itself shows where the finger is. A tick does it for the last move.
    pub(super) fn scrub(&mut self, is_last: bool) {
        let Some((open, content)) = self.precise.open.as_mut().zip(self.content.as_ref()) else { return };
        if open.sought != open.time && (is_last || open.sought_at.elapsed() >= SCRUB) {
            open.sought = open.time;
            open.sought_at = Instant::now();
            content.screen.playback.seek(open.time);
        }
    }

    fn move_precisely(&mut self, time: f64, cx: &mut Context<Self>) {
        let time = time.clamp(0.0, self.duration().max(0.0));
        let Some(open) = &mut self.precise.open else { return };
        open.time = time;
        self.sought = Some(time);
        self.scrub(false);
        self.tell_time();
        self.wake(cx);
    }

    // On the bar. The finger that opened it goes on in finer steps, and any other one seeks as usual.
    pub(super) fn on_precise_bar(&mut self, pull: Pull, left: Pixels, width: Pixels, cx: &mut Context<Self>) {
        let (Some(film), duration) = (self.film(), self.duration()) else { return };
        let Some(open) = &mut self.precise.open else { return };
        let share = |way: Pixels| f64::from(way / width) * duration;
        match pull {
            Pull::Down => self.hold_bar(true, cx),
            Pull::Start(at) => self.bar_start = share(at.x - left),
            Pull::Move(way) => match open.along {
                Some(_) if way.y > self.precise.foot.y - RETURN => {
                    self.return_to_start(cx);
                    self.precise.foot = way;
                    self.sought = Some((self.bar_start + share(way.x)).clamp(0.0, duration));
                    self.show_replays(true, cx);
                    self.tell_time();
                }
                Some(along) => {
                    let time = open.held + film.seconds(f32::from(way.x - along));
                    self.move_precisely(time, cx);
                }
                None => {
                    let time = self.bar_start + share(way.x);
                    self.move_precisely(time, cx);
                }
            },
            Pull::Tap(at) => {
                self.hold_bar(false, cx);
                self.move_precisely(share(at.x - left), cx);
                self.scrub(true);
            }
            Pull::End { .. } | Pull::Lost => {
                open.along = None;
                self.hold_bar(false, cx);
                self.scrub(true);
            }
        }
        cx.notify();
    }

    fn on_film(&mut self, pull: Pull, middle: Pixels, cx: &mut Context<Self>) {
        let Some(film) = self.film() else { return };
        let Some(open) = &mut self.precise.open else { return };
        match pull {
            Pull::Down | Pull::Lost => {}
            Pull::Start(_) => open.held = open.time,
            // The pictures follow the finger, so pulling them to the right goes back.
            Pull::Move(way) => {
                let time = open.held - film.seconds(f32::from(way.x - way.x.clamp(-SLOP, SLOP)));
                self.move_precisely(time, cx);
            }
            Pull::Tap(at) => {
                let time = open.time + film.seconds(f32::from(at.x - middle));
                self.move_precisely(time, cx);
                self.scrub(true);
            }
            Pull::End { .. } => self.scrub(true),
        }
        cx.notify();
    }

    // The video goes on from there.
    pub(super) fn take_precise(&mut self, plays: bool, cx: &mut Context<Self>) {
        let Some(open) = self.precise.open.take() else { return };
        self.sought = None;
        self.precise.show(false, cx);
        self.seek(open.time, cx);
        if plays || open.resumes {
            self.set_playing(true, cx);
        }
        self.show_controls(cx);
    }

    // The video goes on from where it was.
    pub fn leave_precise(&mut self, cx: &mut Context<Self>) {
        if self.is_precise() {
            self.return_to_start(cx);
            self.sought = None;
            self.show_controls(cx);
        }
    }

    fn return_to_start(&mut self, cx: &mut Context<Self>) {
        let Some((open, content)) = self.precise.open.take().zip(self.content.as_ref()) else { return };
        content.screen.playback.seek(open.from);
        if open.resumes {
            content.screen.playback.play();
        }
        self.precise.show(false, cx);
        self.wake(cx);
    }

    // `room` is what is free of the camera and the edges of the screen.
    pub(super) fn render_precise(&self, room: Edges<Pixels>, cx: &Context<Self>) -> Option<Div> {
        let shown = self.precise.shown();
        if shown <= 0.0 {
            return None;
        }
        let film = self.film()?;
        let is_open = self.is_precise();
        let bar = room.bottom + px(layout(self.is_full()).bar);
        let height = px(TALL * shown);
        // Unfolds below the bar, which goes up for that on the page.
        let (bottom, bar) = if self.is_full() { (bar - px(BELOW_BAR) - height, bar) } else { (px(0.0), bar + height) };
        let time = self.precise.open.as_ref().map(|open| open.time).or(self.status().map(|status| status.position))?;
        let pictures = self.precise.pictures.clone();
        let this = cx.weak_entity();
        let strip = div()
            .id("film")
            .role(Role::Slider)
            .aria_label(text::player::PRECISE.get())
            .absolute()
            .left_0()
            .right_0()
            .bottom(bottom)
            .h(height)
            .overflow_hidden()
            .bg(black(1.0))
            .child(
                canvas(|_, _, _| (), move |bounds, (), window, _| film.paint(&pictures.borrow(), time, bounds, window))
                    .absolute()
                    .size_full(),
            )
            .child(
                div().absolute().inset_0().flex().justify_center().child(div().w(px(CURSOR)).h_full().bg(white(1.0))),
            )
            .when(is_open, |strip| {
                strip.occlude().child(self.precise.finger.area(move |pull, window, cx| {
                    let _ = this.update(cx, |this, cx| {
                        let middle = this.place.whole(this.space(window)).center().x;
                        this.on_film(pull, middle, cx);
                    });
                }))
            });
        let words =
            self.times.chapter.clone().map(|title| div().min_w_0().truncate().text_color(white(0.7)).child(title));
        let words = div()
            .max_w(px(MOST_TIME))
            .h(px(beside(13.0, TIME)))
            .px_3()
            .flex()
            .items_center()
            .gap_2()
            .rounded_full()
            .bg(black(0.7))
            .text_size(px(13.0))
            .font_weight(FontWeight::MEDIUM)
            .child(div().flex_none().child(self.times.place.clone()))
            .children(words);
        let words = div().absolute().left_0().right_0().bottom(bar + px(OVER_BAR)).flex().justify_center().child(words);
        let play = div()
            .id("play-from-here")
            .role(Role::Button)
            .aria_label(text::player::PLAY_FROM_HERE.get())
            .size(px(PLAY))
            .flex()
            .items_center()
            .justify_center()
            .rounded_full()
            .bg(black(GLASS))
            .lights_up_in(white(1.0))
            .when(is_open, |play| {
                play.occlude().on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.take_precise(true, cx)))
            })
            .child(Icon::Play.view(PLAY_ICON, white(1.0)));
        let cancel = div()
            .id("leave-film")
            .role(Role::Button)
            .aria_label(word(Word::Cancel, cx))
            .absolute()
            .top(room.top + px(2.0))
            .right(room.right + px(8.0))
            .h(px(BUTTON))
            .flex()
            .items_center()
            .when(is_open, |cancel| {
                cancel.occlude().on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.leave_precise(cx)))
            })
            .child(
                div()
                    .tall(CANCEL)
                    .px_4()
                    .flex()
                    .items_center()
                    .rounded_full()
                    .bg(black(GLASS))
                    .text_size(px(14.0))
                    .font_weight(FontWeight::MEDIUM)
                    .child(word(Word::Cancel, cx)),
            );
        // On the page, the time would else lie over the button.
        let below_play = if self.is_full() { px(0.0) } else { bar + px(OVER_BAR + beside(13.0, TIME)) };
        let dim = black(DIM * (shown / DIMS).min(1.0));
        Some(
            div().absolute().inset_0().child(div().absolute().inset_0().bg(dim)).child(strip).child(
                div()
                    .absolute()
                    .inset_0()
                    .opacity(shown)
                    .child(words)
                    .child(
                        div()
                            .absolute()
                            .inset_0()
                            .bottom(below_play)
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(play),
                    )
                    .child(cancel),
            ),
        )
    }
}

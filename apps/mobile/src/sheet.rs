use std::rc::Rc;
use std::time::{Duration, Instant};

use ferristube_backend::{Word, word};
use ferristube_ui::icons::Icon;
use ferristube_ui::theme::{Theme, black};
use gpui::prelude::*;
use gpui::{
    AnyElement, AnyEntity, App, ClickEvent, Context, Direction, Div, Entity, FontWeight, Global, ImageSource, Move,
    Pixels, Point, Role, ScrollHandle, SharedString, WeakEntity, Window, div, moved, point, px,
};

use crate::letters::{TEXT, are_large, are_usual, beside, grown, scaled};
use crate::motion::{FALL, FALL_CURVE, RISE, RISE_CURVE, SHEET, Spring};
use crate::over::{Over, Pulled};
use crate::piece::{Piece, filled};
use crate::press::Touchable;
use crate::readers::{Spoken, said};
use crate::slide_up::{OUT, follow, is_up};
use crate::touch::{Finger, Pull};
use crate::video_row::avatar;

const ENTRY: f32 = 48.0;
const HANDLE: f32 = 24.0;
const HANDLE_BAR: (f32, f32) = (40.0, 4.0);
const TITLE: f32 = 44.0;
const NOTE_LINE: f32 = 20.0;
const MOST_NOTE_LINES: usize = 4;
// Letters that fit into a line for sure.
const NOTE_WIDTH: f32 = 42.0;
// Of an entry: its letters, how wide one of them is at most in a usual name, and how high a line is.
const NAME: f32 = 16.0;
const NAME_LETTER: f32 = 0.56;
const NAME_LINE: f32 = 22.0;
const VALUE_LINE: (f32, f32) = (14.0, 20.0);
// Shown while it isn't known what there is to choose from.
const WAITING_ENTRIES: usize = 4;
const MARGIN: f32 = 8.0;
const WIDEST: f32 = 480.0;
// Guessed: the space beside a slider, its name and its number, and how thick it is.
const SLIDER_SIDE: f32 = 16.0;
const SLIDER_NAME: f32 = 96.0;
const SLIDER_NUMBER: f32 = 56.0;
const SLIDER_BAR: f32 = 4.0;
const SLIDER_KNOB: f32 = 18.0;
// For a screen reader, in percent.
const SLIDER_STEP: f64 = 5.0;
// Of the screen's height. Longer lists scroll.
const TALLEST: f32 = 0.7;
// Pulled down by this share of its height, or thrown this fast in pixels per second, it goes away.
const LET_GO: f32 = 0.3;
const THROW: f32 = 500.0;
// How much of its height it gives way to the back gesture.
const LEANS: f32 = 0.15;
const SHADE: f32 = 0.75;
const RADIUS: f32 = 12.0;
// Where the words of an entry begin.
const WORDS: f32 = 52.0;
const SIDE: f32 = 16.0;

pub type Slide = Rc<dyn Fn(f32, &mut App)>;
pub type Act = Rc<dyn Fn(&mut Window, &mut App)>;

#[derive(Clone)]
pub struct Entry {
    pub icon: Option<Icon>,
    pub name: SharedString,
    // In place of an icon. Whoever has no picture gets an empty circle.
    pub photo: Option<Option<ImageSource>>,
    // What it's set to.
    pub value: Option<SharedString>,
    pub act: Act,
}

#[derive(Clone, Default)]
pub struct Menu {
    // For `Sheet::renew`.
    pub id: Option<u64>,
    pub title: Option<SharedString>,
    // Four lines at most, below the title.
    pub note: Option<SharedString>,
    // Above the entries. The sheet stays open while they move.
    pub sliders: Vec<Slider>,
    pub entries: Vec<Entry>,
    // The entries still have to come.
    pub is_waiting: bool,
    // Leaves what is behind it as bright as it is, for what changes there.
    pub is_clear: bool,
    // Let go once the sheet closes. With this, entries can come and go while it's open.
    pub keeps: Option<AnyEntity>,
}

#[derive(Clone)]
pub struct Slider {
    pub name: &'static str,
    pub range: (f32, f32),
    // 1 is written as 100%.
    pub value: f32,
    pub act: Slide,
}

impl Slider {
    fn share(&self) -> f32 {
        let (least, most) = self.range;
        ((self.value - least) / (most - least)).clamp(0.0, 1.0)
    }
}

impl Entry {
    pub fn new(icon: Icon, name: impl Into<SharedString>, act: Act) -> Self {
        Self { icon: Some(icon), name: name.into(), photo: None, value: None, act }
    }

    pub fn person(name: impl Into<SharedString>, photo: Option<ImageSource>, act: Act) -> Self {
        Self { icon: None, name: name.into(), photo: Some(photo), value: None, act }
    }

    pub fn set_to(self, value: impl Into<SharedString>) -> Self {
        Self { value: Some(value.into()), ..self }
    }

    // In a sheet of this width. With large letters, a long name gets two lines, and the value goes below it.
    fn height(&self, width: Pixels) -> f32 {
        if !are_large() {
            return grown(ENTRY, &[(NAME, NAME_LINE)]);
        }
        #[expect(clippy::cast_precision_loss, reason = "no name is that long")]
        let wide = self.name.chars().count() as f32 * scaled(NAME) * NAME_LETTER;
        let lines = if wide > f32::from(width) - WORDS - SIDE { 2.0 } else { 1.0 };
        let value = if self.value.is_some() { beside(VALUE_LINE.0, VALUE_LINE.1) } else { 0.0 };
        ENTRY - NAME_LINE + beside(NAME, NAME_LINE) * lines + value
    }

    // One of several, with a mark if it's the one.
    pub fn choice(name: impl Into<SharedString>, is_chosen: bool, act: Act) -> Self {
        Self { icon: is_chosen.then_some(Icon::Check), name: name.into(), photo: None, value: None, act }
    }
}

// Nobody can read a sheet and aim at it in less time than this after it came, or after the last tap that didn't count.
const LEAST_REST: Duration = Duration::from_millis(250);
// The same where the tap was that led to it: a finger that presses once more there means the last sheet.
const REST_ON_SPOT: Duration = Duration::from_millis(450);
const SPOT: f64 = 48.0;

// Which taps are meant for what is on the sheet now. Someone who taps on and on never gets through.
#[derive(Default)]
pub struct Guard {
    // Since when it has shown without a tap that came too early. Nothing until it's drawn.
    since: Option<Instant>,
    // Where the last sheet was pressed, if this one came from it.
    spot: Option<Point<Pixels>>,
    pressed: Option<(Instant, Point<Pixels>)>,
}

impl Guard {
    pub fn begin(&mut self) {
        self.since = None;
        self.spot = self.pressed.take().filter(|(at, _)| at.elapsed() < Duration::from_secs(1)).map(|(_, spot)| spot);
    }

    pub fn on_drawn(&mut self) {
        self.since.get_or_insert_with(Instant::now);
    }

    pub fn takes(&mut self, at: Point<Pixels>) -> bool {
        let is_on_spot = self.spot.is_some_and(|spot| (spot - at).magnitude() < SPOT);
        let rest = if is_on_spot { REST_ON_SPOT } else { LEAST_REST };
        let is_meant = self.since.is_some_and(|since| since.elapsed() >= rest);
        if is_meant {
            self.pressed = Some((Instant::now(), at));
        } else if self.since.is_some() {
            self.since = Some(Instant::now());
        }
        is_meant
    }
}

struct TheSheet(WeakEntity<Sheet>);

impl Global for TheSheet {}

// Comes up from below, over everything else.
pub struct Sheet {
    menu: Menu,
    // 0 is out of sight, 1 is up.
    place: Spring,
    is_open: bool,
    guard: Guard,
    held: f32,
    finger: Finger,
    over: Over,
    fingers: Vec<Finger>,
    // Where on its track a finger took a slider, from 0 to 1.
    slid_from: f32,
    scroll: ScrollHandle,
    // What is on it stays as it was drawn while it moves.
    body: Entity<Piece<Self>>,
}

// Where it is once it's up.
#[derive(Clone, Copy)]
struct Room {
    left: Pixels,
    width: Pixels,
    height: Pixels,
    bottom: Pixels,
}

impl Sheet {
    pub fn new(cx: &mut Context<Self>) -> Self {
        cx.set_global(TheSheet(cx.weak_entity()));
        Self {
            menu: Menu::default(),
            place: Spring::at(0.0),
            is_open: false,
            guard: Guard::default(),
            held: 1.0,
            finger: Finger::default(),
            over: Over::default(),
            fingers: Vec::new(),
            slid_from: 0.0,
            scroll: ScrollHandle::new(),
            body: Piece::new(Self::render_body, cx),
        }
    }

    // From wherever in the app something is asked. One that was just pressed is still busy, so it comes right after.
    pub fn ask(menu: Menu, cx: &mut App) {
        cx.defer(move |cx| {
            let Some(TheSheet(sheet)) = cx.try_global() else { return };
            let _ = sheet.clone().update(cx, |sheet, cx| sheet.open(menu, cx));
        });
    }

    // In place of the one with the same id. Nothing comes up any more if the person has closed that meanwhile.
    pub fn renew_open(menu: Menu, cx: &mut App) {
        let Some(TheSheet(sheet)) = cx.try_global() else { return };
        let _ = sheet.clone().update(cx, |sheet, cx| sheet.renew(menu, cx));
    }

    pub fn open(&mut self, menu: Menu, cx: &mut Context<Self>) {
        self.fingers.resize_with(menu.sliders.len(), Finger::default);
        self.menu = menu;
        self.scroll = ScrollHandle::new();
        self.is_open = true;
        self.guard.begin();
        self.place.glide(1.0, RISE, RISE_CURVE, cx);
        cx.notify();
    }

    // Shows this one if it's about the same as the open one. Returns whether it was.
    pub fn renew(&mut self, menu: Menu, cx: &mut Context<Self>) -> bool {
        let is_same = self.is_open() && menu.id.is_some() && self.menu.id == menu.id;
        if is_same {
            // What there is to choose from has only come up now.
            let has_loaded = self.menu.is_waiting && !menu.is_waiting;
            let has_moved = menu.keeps.is_some() && self.menu.entries.len() != menu.entries.len();
            if has_loaded || has_moved {
                self.guard.begin();
            }
            self.fingers.resize_with(menu.sliders.len(), Finger::default);
            self.menu = menu;
            cx.notify();
        }
        is_same
    }

    pub fn close(&mut self, cx: &mut Context<Self>) {
        self.is_open = false;
        self.menu.keeps = None;
        self.place.glide(0.0, FALL, FALL_CURVE, cx);
        cx.notify();
    }

    pub fn is_open(&self) -> bool {
        self.is_open
    }

    // Follows the back gesture, from 0 to 1.
    pub fn lean(&mut self, share: f32, cx: &mut Context<Self>) {
        self.place = Spring::at(1.0 - LEANS * share);
        cx.notify();
    }

    fn pull(&mut self, way: Pixels, height: Pixels) {
        self.place = Spring::at((self.held - way / height.max(px(1.0))).clamp(0.0, 1.0));
    }

    fn let_go(&mut self, speed: f32, height: Pixels, cx: &App) {
        let is_thrown = speed.abs() > THROW;
        self.is_open = if is_thrown { speed < 0.0 } else { self.place.value() > 1.0 - LET_GO };
        if !self.is_open {
            self.menu.keeps = None;
        }
        let speed = -speed / f32::from(height).max(1.0);
        self.place.throw(if self.is_open { 1.0 } else { 0.0 }, speed, SHEET, cx);
    }

    fn on_pull(&mut self, pull: Pull, height: Pixels, cx: &App) {
        match pull {
            Pull::Down | Pull::Tap(_) | Pull::Lost => {}
            Pull::Start(_) => self.held = self.place.value(),
            Pull::Move(way) => self.pull(way.y, height),
            Pull::End { speed, .. } => self.let_go(speed.y, height, cx),
        }
    }

    fn on_over(&mut self, pulled: Pulled, height: Pixels, cx: &App) {
        self.held = 1.0;
        match pulled {
            Pulled::Move(way) => self.pull(way, height),
            Pulled::End { speed } => self.let_go(speed, height, cx),
        }
    }

    fn above(&self) -> f32 {
        HANDLE + if self.menu.title.is_some() { title_height() } else { 0.0 } + self.note_height()
    }

    #[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "a line has few letters")]
    fn note_lines(&self) -> usize {
        // As many letters as before fill more lines.
        let (width, most) = match are_usual() {
            true => (NOTE_WIDTH as usize, MOST_NOTE_LINES),
            false => ((NOTE_WIDTH * TEXT / scaled(TEXT)) as usize, 2 * MOST_NOTE_LINES),
        };
        let lines = self.menu.note.as_ref().map_or(0, |note| note.chars().count().div_ceil(width.max(1)));
        lines.min(most)
    }

    #[expect(clippy::cast_precision_loss, reason = "there are few lines")]
    fn note_height(&self) -> f32 {
        let lines = self.note_lines();
        if lines == 0 { 0.0 } else { beside(TEXT, NOTE_LINE) * lines as f32 + MARGIN }
    }

    #[expect(clippy::cast_precision_loss, reason = "nobody has that many entries")]
    fn room(&self, window: &Window) -> Room {
        let (safe, space) = (window.insets().safe_area, window.viewport_size());
        let waiting = if self.menu.is_waiting { WAITING_ENTRIES } else { 0 };
        let width = (space.width - safe.left - safe.right - px(2.0 * MARGIN)).min(px(WIDEST));
        let entries: f32 = self.menu.entries.iter().map(|entry| entry.height(width)).sum();
        let rows = entries + slider_height() * self.menu.sliders.len() as f32 + ENTRY * waiting as f32;
        let height = px(rows + MARGIN + self.above()).min(space.height * TALLEST);
        Room { left: (space.width - width) / 2.0, width, height, bottom: safe.bottom + px(MARGIN) }
    }

    // The track begins at `left` and is `width` wide.
    fn on_slide(&mut self, index: usize, pull: Pull, left: Pixels, width: Pixels, cx: &mut Context<Self>) {
        let share = |x: Pixels| (x - left) / width.max(px(1.0));
        let at = match pull {
            Pull::Start(at) => {
                self.slid_from = share(at.x);
                return;
            }
            Pull::Move(way) => self.slid_from + way.x / width.max(px(1.0)),
            Pull::Tap(at) => share(at.x),
            Pull::Down | Pull::Lost | Pull::End { .. } => return,
        };
        let Some(slider) = self.menu.sliders.get(index) else { return };
        let (least, most) = slider.range;
        self.set_slider(index, least + at * (most - least), cx);
    }

    fn set_slider(&mut self, index: usize, value: f32, cx: &mut Context<Self>) {
        let Some(slider) = self.menu.sliders.get_mut(index) else { return };
        let (least, most) = slider.range;
        slider.value = value.clamp(least, most);
        let (act, value) = (slider.act.clone(), slider.value);
        act(value, cx);
        cx.notify();
    }

    fn render_slider(
        &self,
        index: usize,
        left: Pixels,
        width: Pixels,
        theme: &Theme,
        cx: &Context<Self>,
    ) -> Option<Div> {
        let (slider, finger) = (self.menu.sliders.get(index)?, self.fingers.get(index)?);
        // With large letters, the name and the number are above the track.
        let is_large = are_large();
        let words = if is_large { 0.0 } else { SLIDER_NAME + SLIDER_NUMBER };
        let track = (width - px(2.0 * SLIDER_SIDE + words)).max(px(1.0));
        let from = left + px(SLIDER_SIDE + if is_large { 0.0 } else { SLIDER_NAME });
        let share = slider.share();
        let (this, reader) = (cx.weak_entity(), cx.weak_entity());
        let percent = |value: f32| f64::from((value * 100.0).round());
        let (least, most) = slider.range;
        #[expect(clippy::cast_possible_truncation, reason = "it's a few percent")]
        let move_by = move |way: f64, cx: &mut App| {
            let _ = reader.update(cx, |this, cx| {
                let value = this.menu.sliders.get(index).map(|slider| slider.value + way as f32 / 100.0);
                this.set_slider(index, value.unwrap_or_default(), cx);
            });
        };
        let bar = div().absolute().top(px((ENTRY - SLIDER_BAR) / 2.0)).left_0().h(px(SLIDER_BAR)).rounded_full();
        let slide = div()
            .id(slider.name)
            .aria_label(slider.name)
            .slides(percent(slider.value), percent(least)..percent(most), SLIDER_STEP, move_by)
            .relative()
            .flex_none()
            .w(track)
            .map(|slide| if is_large { slide.h(px(ENTRY)) } else { slide.h_full() })
            .child(bar.w_full().bg(theme.outline))
            .child(
                div()
                    .absolute()
                    .top(px((ENTRY - SLIDER_BAR) / 2.0))
                    .left_0()
                    .h(px(SLIDER_BAR))
                    .w(track * share)
                    .rounded_full()
                    .bg(theme.text),
            )
            .child(
                div()
                    .absolute()
                    .top(px((ENTRY - SLIDER_KNOB) / 2.0))
                    .left(track * share - px(SLIDER_KNOB / 2.0))
                    .size(px(SLIDER_KNOB))
                    .rounded_full()
                    .bg(theme.text),
            )
            .child(finger.area(move |pull, _, cx| {
                let _ = this.update(cx, |this, cx| this.on_slide(index, pull, from, track, cx));
            }));
        let number = div().flex_1().text_right().text_size(px(14.0)).text_color(theme.text_secondary);
        let number = number.child(SharedString::from(format!("{:.0}%", slider.value * 100.0)));
        if is_large {
            let words = div().flex().text_size(px(16.0)).line_height(px(NAME_LINE)).child(slider.name).child(number);
            let row = div().flex_none().h(px(slider_height())).px(px(SLIDER_SIDE)).pt(px(MARGIN));
            return Some(row.direction(Direction::LeftToRight).child(words).child(slide));
        }
        Some(
            div()
                .flex_none()
                .h(px(ENTRY))
                .px(px(SLIDER_SIDE))
                .flex()
                .items_center()
                .direction(Direction::LeftToRight)
                .child(div().flex_none().w(px(SLIDER_NAME)).text_size(px(16.0)).child(slider.name))
                .child(slide)
                .child(number),
        )
    }

    fn render_entry(
        &self,
        index: usize,
        entry: &Entry,
        width: Pixels,
        theme: &Theme,
        cx: &Context<Self>,
    ) -> impl IntoElement + use<> {
        let act = entry.act.clone();
        div()
            .id(index)
            .role(Role::MenuItem)
            .aria_label(entry.name.clone())
            .flex_none()
            .h(px(entry.height(width)))
            .px(px(SIDE))
            .flex()
            .items_center()
            .gap(px(WORDS - SIDE - 24.0))
            .ripples(theme)
            .on_click(cx.listener(move |this, event: &ClickEvent, window, cx| {
                // It still shows while it goes away.
                if this.is_open && this.guard.takes(event.position()) {
                    this.close(cx);
                    act(window, cx);
                }
            }))
            .child(match (entry.icon, &entry.photo) {
                (None, Some(photo)) => avatar(photo.clone(), 24.0, theme).into_any_element(),
                (Some(icon), _) => icon.view(24.0, theme.text).into_any_element(),
                (None, None) => div().flex_none().size(px(24.0)).into_any_element(),
            })
            .map(|row| {
                let value = entry.value.clone().map(|value| {
                    let value = div().max_w(px(180.0)).truncate().text_size(px(14.0)).child(value);
                    value.text_color(theme.text_secondary)
                });
                let words = div().flex_1().min_w_0().text_size(px(NAME));
                if !are_large() {
                    return row.child(words.truncate().child(entry.name.clone())).children(value);
                }
                let name = div().line_height(px(NAME_LINE)).line_clamp(2).text_ellipsis().child(entry.name.clone());
                row.child(words.child(name).children(value.map(|value| value.line_height(px(VALUE_LINE.1)))))
            })
    }

    fn render_body(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.global::<Theme>().clone();
        let room = self.room(window);
        let height = room.height;
        let (puller, over) = (cx.weak_entity(), cx.weak_entity());
        let sliders = (0..self.menu.sliders.len())
            .filter_map(|index| self.render_slider(index, room.left, room.width, &theme, cx));
        let entries = self.menu.entries.iter().enumerate();
        let waiting = if self.menu.is_waiting { WAITING_ENTRIES } else { 0 };
        let (bar_width, bar_height) = HANDLE_BAR;
        let handle = div().w(px(bar_width)).h(px(bar_height)).rounded_full().bg(theme.outline);
        let title = self.menu.title.clone().map(|title| {
            div()
                .h(px(title_height()))
                .px(px(SIDE))
                .flex()
                .items_center()
                .text_size(px(18.0))
                .font_weight(FontWeight::BOLD)
                .child(said(Role::Heading, title).min_w_0().truncate())
        });
        let note = self.menu.note.clone().map(|note| {
            said(Role::Paragraph, note)
                .h(px(self.note_height()))
                .px(px(SIDE))
                .text_size(px(14.0))
                .line_height(px(NOTE_LINE))
                .text_color(theme.text_secondary)
                .line_clamp(self.note_lines())
        });
        let area = self.over.area(is_up(&self.scroll), move |pulled, window, cx| {
            let _ = over.update(cx, |this, cx| {
                this.on_over(pulled, height, cx);
                follow(matches!(pulled, Pulled::Move(_)), window, cx);
            });
        });
        div()
            .size_full()
            .occlude()
            .overflow_hidden()
            .rounded(px(RADIUS))
            .bg(theme.menu)
            .flex()
            .flex_col()
            .child(
                div()
                    .relative()
                    .flex_none()
                    .h(px(self.above()))
                    .child(self.finger.area(move |pull, window, cx| {
                        let _ = puller.update(cx, |this, cx| {
                            this.on_pull(pull, height, cx);
                            follow(pull.is_moving(), window, cx);
                        });
                    }))
                    .child(div().h(px(HANDLE)).flex().items_center().justify_center().child(handle))
                    .children(title)
                    .children(note),
            )
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .child(
                        div()
                            .id("entries")
                            .size_full()
                            .pb(px(MARGIN))
                            .flex()
                            .flex_col()
                            .overflow_y_scroll()
                            .restrict_scroll_to_axis()
                            .track_scroll(&self.scroll)
                            .children(sliders)
                            .children(
                                entries.map(|(index, entry)| self.render_entry(index, entry, room.width, &theme, cx)),
                            )
                            .children((0..waiting).map(|_| waiting_entry(&theme))),
                    )
                    .child(area),
            )
            .into_any_element()
    }
}

fn title_height() -> f32 {
    grown(TITLE, &[(18.0, 26.0)])
}

fn slider_height() -> f32 {
    if are_large() { ENTRY + MARGIN + beside(NAME, NAME_LINE) } else { ENTRY }
}

fn waiting_entry(theme: &Theme) -> impl IntoElement + use<> {
    let bar = |width: f32| div().h(px(14.0)).w(px(width)).rounded(px(4.0)).bg(theme.chip);
    div()
        .flex_none()
        .h(px(ENTRY))
        .px(px(SIDE))
        .flex()
        .items_center()
        .gap(px(WORDS - SIDE - 24.0))
        .child(bar(24.0))
        .child(bar(120.0))
}

impl Render for Sheet {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let page = div().absolute().inset_0();
        if !self.is_open && !(self.place.is_running() && self.place.value() > OUT) {
            return page;
        }
        self.guard.on_drawn();
        let shown = self.place.follow(window).clamp(0.0, 1.0);
        let Room { left, width, height, bottom } = self.room(window);
        let shift = point(px(0.0), (height + bottom) * (1.0 - shown));
        let below = Move { shift, opacity: self.place.solid(), ..Move::default() };
        let body = div().absolute().left(left).w(width).bottom(bottom).h(height).child(filled(&self.body));
        page.child(
            div()
                .id("shade")
                .role(Role::Button)
                .aria_label(word(Word::Close, cx))
                .absolute()
                .inset_0()
                .occlude()
                .when(!self.menu.is_clear, |shade| shade.bg(black(SHADE * shown)))
                .on_click(cx.listener(|this, event: &ClickEvent, _, cx| {
                    if this.is_open && this.guard.takes(event.position()) {
                        this.close(cx);
                    }
                })),
        )
        .child(moved(body, below))
    }
}

use std::rc::Rc;
use std::time::Duration;

use ferristube_ui::icons::Icon;
use ferristube_ui::motion::Presence;
use ferristube_ui::theme::{Theme, black};
use gpui::prelude::*;
use gpui::{
    App, Context, Direction, Div, FontWeight, ImageSource, Pixels, Role, ScrollHandle, SharedString, Window, div, px,
};

use crate::touch::{Finger, Pull};
use crate::video_row::avatar;

const OPEN: Duration = Duration::from_millis(250);
const CLOSE: Duration = Duration::from_millis(200);
const ENTRY: f32 = 48.0;
const HANDLE: f32 = 24.0;
const TITLE: f32 = 44.0;
const NOTE_LINE: f32 = 20.0;
const MOST_NOTE_LINES: usize = 4;
// Letters that fit into a line for sure.
const NOTE_WIDTH: usize = 42;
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
// Of the screen's height. Longer lists scroll.
const TALLEST: f32 = 0.7;
// Pulled down this far, or thrown this fast in pixels per second, it goes away.
const LET_GO: f32 = 60.0;
const THROW: f32 = 600.0;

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

    // One of several, with a mark if it's the one.
    pub fn choice(name: impl Into<SharedString>, is_chosen: bool, act: Act) -> Self {
        Self { icon: is_chosen.then_some(Icon::Check), name: name.into(), photo: None, value: None, act }
    }
}

// Comes up from below, over everything else.
pub struct Sheet {
    menu: Menu,
    presence: Presence,
    finger: Finger,
    fingers: Vec<Finger>,
    // Where on its track a finger took a slider, from 0 to 1.
    slid_from: f32,
    scroll: ScrollHandle,
    pulled: Pixels,
}

impl Sheet {
    pub fn new() -> Self {
        Self {
            menu: Menu::default(),
            presence: Presence::hidden().lasting(OPEN, CLOSE),
            finger: Finger::default(),
            fingers: Vec::new(),
            slid_from: 0.0,
            scroll: ScrollHandle::new(),
            pulled: px(0.0),
        }
    }

    pub fn open(&mut self, menu: Menu, cx: &mut Context<Self>) {
        self.fingers.resize_with(menu.sliders.len(), Finger::default);
        self.menu = menu;
        self.scroll = ScrollHandle::new();
        self.pulled = px(0.0);
        self.presence.set(true);
        cx.notify();
    }

    // Shows this one if it's about the same as the open one. Returns whether it was.
    pub fn renew(&mut self, menu: Menu, cx: &mut Context<Self>) -> bool {
        let is_same = self.is_open() && menu.id.is_some() && self.menu.id == menu.id;
        if is_same {
            self.fingers.resize_with(menu.sliders.len(), Finger::default);
            self.menu = menu;
            cx.notify();
        }
        is_same
    }

    pub fn close(&mut self, cx: &mut Context<Self>) {
        self.presence.set(false);
        cx.notify();
    }

    pub fn is_open(&self) -> bool {
        self.presence.is_shown()
    }

    // Follows the back gesture, from 0 to 1.
    pub fn lean(&mut self, share: f32, cx: &mut Context<Self>) {
        self.pulled = px(LET_GO * share);
        cx.notify();
    }

    fn on_pull(&mut self, pull: Pull, cx: &mut Context<Self>) {
        match pull {
            Pull::Down | Pull::Start(_) | Pull::Tap(_) | Pull::Lost => return,
            Pull::Move(way) => self.pulled = way.y.max(px(0.0)),
            Pull::End { way, speed } if way.y > px(LET_GO) || speed.y > THROW => self.presence.set(false),
            Pull::End { .. } => self.pulled = px(0.0),
        }
        cx.notify();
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
        let Some(slider) = self.menu.sliders.get_mut(index) else { return };
        let (least, most) = slider.range;
        slider.value = least + at.clamp(0.0, 1.0) * (most - least);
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
        let track = (width - px(2.0 * SLIDER_SIDE + SLIDER_NAME + SLIDER_NUMBER)).max(px(1.0));
        let from = left + px(SLIDER_SIDE + SLIDER_NAME);
        let share = slider.share();
        let this = cx.weak_entity();
        let bar = div().absolute().top(px((ENTRY - SLIDER_BAR) / 2.0)).left_0().h(px(SLIDER_BAR)).rounded_full();
        let slide = div()
            .id(slider.name)
            .role(Role::Slider)
            .aria_label(slider.name)
            .relative()
            .flex_none()
            .w(track)
            .h_full()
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
                .child(number.child(SharedString::from(format!("{:.0}%", slider.value * 100.0)))),
        )
    }

    fn render_entry(&self, index: usize, entry: &Entry, theme: &Theme, cx: &Context<Self>) -> impl IntoElement + use<> {
        let act = entry.act.clone();
        let pressed = theme.chip;
        div()
            .id(index)
            .role(Role::MenuItem)
            .aria_label(entry.name.clone())
            .flex_none()
            .h(px(ENTRY))
            .px_4()
            .flex()
            .items_center()
            .gap_4()
            .active(move |entry| entry.bg(pressed))
            .on_click(cx.listener(move |this, _, window, cx| {
                this.close(cx);
                act(window, cx);
            }))
            .child(match (entry.icon, &entry.photo) {
                (None, Some(photo)) => avatar(photo.clone(), 24.0, theme).into_any_element(),
                (Some(icon), _) => icon.view(24.0, theme.text).into_any_element(),
                (None, None) => div().flex_none().size(px(24.0)).into_any_element(),
            })
            .child(div().flex_1().min_w_0().truncate().text_size(px(16.0)).child(entry.name.clone()))
            .children(entry.value.clone().map(|value| {
                let value = div().max_w(px(180.0)).truncate().text_size(px(14.0)).child(value);
                value.text_color(theme.text_secondary)
            }))
    }
}

fn waiting_entry(theme: &Theme) -> impl IntoElement + use<> {
    let bar = |width: f32| div().h(px(14.0)).w(px(width)).rounded(px(4.0)).bg(theme.chip);
    div().flex_none().h(px(ENTRY)).px_4().flex().items_center().gap_4().child(bar(24.0)).child(bar(120.0))
}

impl Render for Sheet {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let page = div().absolute().inset_0();
        let Some(look) = self.presence.look(cx) else { return page };
        look.follow(window);
        let theme = cx.global::<Theme>().clone();
        let safe = window.insets().safe_area;
        let space = window.viewport_size();
        let above = HANDLE + if self.menu.title.is_some() { TITLE } else { 0.0 };
        let note_lines = self.menu.note.as_ref().map_or(0, |note| note.chars().count().div_ceil(NOTE_WIDTH));
        let note_lines = note_lines.min(MOST_NOTE_LINES);
        let note_height = if note_lines == 0 { 0.0 } else { NOTE_LINE * note_lines as f32 + MARGIN };
        let above = above + note_height;
        let waiting = if self.menu.is_waiting { WAITING_ENTRIES } else { 0 };
        let rows = self.menu.entries.len() + self.menu.sliders.len() + waiting;
        let list = px(ENTRY * rows as f32 + MARGIN);
        let height = (list + px(above)).min(space.height * TALLEST);
        let width = (space.width - safe.left - safe.right - px(2.0 * MARGIN)).min(px(WIDEST));
        let hidden = (height + safe.bottom + px(MARGIN)) * (1.0 - look.value) + self.pulled;
        let this = cx.weak_entity();
        let left = (space.width - width) / 2.0;
        let sliders =
            (0..self.menu.sliders.len()).filter_map(|index| self.render_slider(index, left, width, &theme, cx));
        let entries = self.menu.entries.iter().enumerate();
        page.child(
            div()
                .id("shade")
                .role(Role::Button)
                .aria_label("Close")
                .absolute()
                .inset_0()
                .occlude()
                .when(!self.menu.is_clear, |shade| shade.bg(black(0.6 * look.value)))
                .on_click(cx.listener(|this, _, _, cx| this.close(cx))),
        )
        .child(
            div()
                .absolute()
                .left((space.width - width) / 2.0)
                .w(width)
                .bottom(safe.bottom + px(MARGIN) - hidden)
                .h(height)
                .occlude()
                .overflow_hidden()
                .rounded(px(12.0))
                .bg(theme.menu)
                .flex()
                .flex_col()
                .child(
                    div()
                        .relative()
                        .flex_none()
                        .h(px(above))
                        .child(self.finger.area(move |pull, _, cx| {
                            let _ = this.update(cx, |this, cx| this.on_pull(pull, cx));
                        }))
                        .child(
                            div()
                                .h(px(HANDLE))
                                .flex()
                                .items_center()
                                .justify_center()
                                .child(div().w(px(36.0)).h(px(4.0)).rounded_full().bg(theme.outline)),
                        )
                        .children(self.menu.title.clone().map(|title| {
                            div()
                                .h(px(TITLE))
                                .px_4()
                                .flex()
                                .items_center()
                                .text_size(px(18.0))
                                .font_weight(FontWeight::BOLD)
                                .child(div().min_w_0().truncate().child(title))
                        }))
                        .children(self.menu.note.clone().map(|note| {
                            div()
                                .h(px(note_height))
                                .px_4()
                                .text_size(px(14.0))
                                .line_height(px(20.0))
                                .text_color(theme.text_secondary)
                                .line_clamp(note_lines)
                                .child(note)
                        })),
                )
                .child(
                    div()
                        .id("entries")
                        .flex_1()
                        .min_h_0()
                        .pb(px(MARGIN))
                        .flex()
                        .flex_col()
                        .overflow_y_scroll()
                        .restrict_scroll_to_axis()
                        .track_scroll(&self.scroll)
                        .children(sliders)
                        .children(entries.map(|(index, entry)| self.render_entry(index, entry, &theme, cx)))
                        .children((0..waiting).map(|_| waiting_entry(&theme))),
                ),
        )
    }
}

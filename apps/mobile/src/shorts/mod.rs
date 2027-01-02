mod buttons;
mod captions;
mod deeds;
mod menu;
mod overlay;
mod panel;
mod quality;
mod remote;
mod seek_bar;
mod short;
mod swipe;
mod system;

use std::cell::Cell;
use std::mem::{replace, take};
use std::rc::Rc;

use anyhow::Result;
use ferristube_backend::{Backend, Hdr, Word, unless_offline, word};
use ferristube_gpui_sys::shows_hdr;
use ferristube_innertube::{Short as Found, ShortLink, ShortsOrder, Target};
use ferristube_text as text;
use ferristube_tidy::{Listed, ListedKind};
use ferristube_ui::icons::Icon;
use ferristube_ui::theme::white;
use gpui::prelude::*;
use gpui::{
    AnyElement, Context, Entity, EventEmitter, Move, Pixels, Role, ScrollEvent, SharedString, Size, Subscription, Task,
    Window, div, img, moved, point, px, rgb, size, unread,
};
use log::Level;

use self::panel::PanelState;
use self::short::{Manner, Short, ShortEvent};
use crate::connection::Connection;
use crate::destination::PageEvent;
use crate::letters::Grows;
use crate::on_air::{OnAir, Source};
use crate::piece::{Piece, filled, filled_while};
use crate::player::Player;
use crate::press::Touchable;
use crate::settings::Settings;
use crate::strip::Strip;
use crate::tabs::bar_height;
use crate::tools::Tools;
use crate::top_bar::TOP_BAR;
use crate::touch::Finger;
use crate::watch::{Comments, CommentsEvent};
use crate::wide::{is_large, page_insets, page_width};

// More are asked for once so few are left.
const FEW: usize = 4;
// So many after the current one load ahead. Only the first of them also has its pictures ready.
const AHEAD: usize = 2;
// Someone who hides nearly everything still gets a Short.
const MAX_SKIPS: u8 = 10;

// Shorts, one below the other. A tab has one, and each Short that is opened from somewhere else starts another.
pub struct ShortsPage {
    backend: Backend,
    air: Entity<OnAir>,
    // Whether it opened over another page.
    is_over: bool,
    first: First,
    order: Option<ShortsOrder>,
    // The current Short in `order`, and how far below the first one it is.
    at: usize,
    place: i32,
    // The current one and its neighbours, the first one first.
    slots: Vec<Slot>,
    // The one that glides away, or that the finger pulls in from above. Else it's the next one that has its video open.
    other: Option<usize>,
    strip: Strip,
    finger: Finger,
    pull: swipe::PullState,
    settle: Option<Task<()>>,
    more: Option<Task<()>>,
    waits_for_more: bool,
    manner: Rc<Cell<Manner>>,
    panel: PanelState,
    comments: Entity<Comments>,
    // The buttons on top.
    bar: Entity<Piece<Self>>,
    // Whether it's the page on top, in a window that shows.
    is_shown: bool,
    is_visible: bool,
    // Playing when another page came over it.
    goes_on: bool,
    // How many in a row were left out.
    skips: u8,
    _subscriptions: [Subscription; 6],
}

// The Short that YouTube picks when nothing says where to start.
enum First {
    Unknown,
    Loading { _load: Task<()> },
    Failed,
    Known,
}

// How many times as high as wide a page is on a large window, which is the shape of most Shorts.
const TALLER: f32 = 16.0 / 9.0;

struct Slot {
    index: usize,
    place: i32,
    view: Entity<Short>,
    _events: Subscription,
    _changes: Subscription,
}

impl EventEmitter<PageEvent> for ShortsPage {}

// Something about the current one, for the computers.
pub struct ShortChanged;

impl EventEmitter<ShortChanged> for ShortsPage {}

// What a Short has for itself: everything above the tabs.
fn space(window: &Window) -> Size<Pixels> {
    let whole = window.viewport_size();
    let height = (whole.height - bar_height(window)).max(px(1.0));
    size(if is_large(window) { (height / TALLER).min(px(page_width(window))) } else { whole.width }, height)
}

// Where it begins.
fn left_of(window: &Window) -> Pixels {
    match is_large(window) {
        true => page_insets(window).left + (px(page_width(window)) - space(window).width) / 2.0,
        false => px(0.0),
    }
}

fn manner(speed: f64, window: &Window) -> Manner {
    let is_hdr = shows_hdr(window);
    let across = f32::from(space(window).width).min(f32::from(space(window).height)) * window.scale_factor();
    #[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "a screen isn't that wide")]
    let rows = across.round() as u32;
    Manner { rows, hdr: Hdr::new(is_hdr, is_hdr), speed }
}

impl ShortsPage {
    // Without a link, YouTube picks where to start.
    pub fn new(link: Option<ShortLink>, air: Entity<OnAir>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let comments = cx.new(Comments::new);
        let subscriptions = [
            cx.subscribe(&comments, |this, _, event, cx| match event {
                // It opens them once it knows where they are.
                CommentsEvent::Changed | CommentsEvent::Retry => cx.notify(),
                CommentsEvent::Follow(target) => this.follow(target, cx),
                CommentsEvent::Say(text) => cx.emit(PageEvent::Say(text.clone())),
                CommentsEvent::Needs(deed) => cx.emit(PageEvent::Needs(*deed)),
                CommentsEvent::Menu(menu) => cx.emit(PageEvent::Menu(menu.clone())),
                CommentsEvent::Write(writing) => cx.emit(PageEvent::Write(writing.clone())),
            }),
            cx.subscribe(&air, Self::on_pressed),
            cx.observe_window_visibility(window, |this, visibility, _, cx| {
                this.on_visible(visibility.is_visible(), cx);
            }),
            cx.observe_global::<Connection>(Self::follow_limit),
            cx.observe_global::<Settings>(Self::follow_limit),
            cx.on_release(|this, cx| this.air.update(cx, |air, cx| air.clear(Source::Short, cx))),
        ];
        let mut this = Self {
            backend: cx.global::<Backend>().clone(),
            air,
            is_over: link.is_some(),
            first: First::Unknown,
            order: None,
            at: 0,
            place: 0,
            slots: Vec::new(),
            other: None,
            strip: Strip::new(),
            finger: Finger::default(),
            pull: swipe::PullState::default(),
            settle: None,
            more: None,
            waits_for_more: false,
            manner: Rc::new(Cell::new(manner(1.0, window))),
            panel: PanelState::new(),
            comments,
            bar: Piece::new(Self::render_bar, cx),
            is_shown: false,
            is_visible: true,
            goes_on: false,
            skips: 0,
            _subscriptions: subscriptions,
        };
        if let Some(link) = link {
            this.start(link, None, cx);
        }
        this
    }

    // From now on it's what the person sees.
    pub fn show(&mut self, cx: &mut Context<Self>) {
        if self.is_shown {
            return;
        }
        self.is_shown = true;
        if matches!(self.first, First::Unknown) {
            self.load_first(cx);
        }
        let goes_on = take(&mut self.goes_on);
        if let Some(short) = self.current().cloned() {
            short.update(cx, |short, cx| {
                if !short.is_current() {
                    short.enter(cx);
                } else if goes_on {
                    short.set_playing(true, cx);
                }
                short.show_again(cx);
            });
        }
        self.arrange(cx);
    }

    // Something else came over it. It keeps its picture for when that goes away.
    pub fn rest(&mut self, cx: &mut Context<Self>) {
        if !self.is_shown {
            return;
        }
        self.is_shown = false;
        self.arrive(cx);
        self.goes_on = self.is_playing(cx);
        self.pause(cx);
        for slot in self.slots.iter().filter(|slot| slot.index != self.at) {
            slot.view.update(cx, Short::close);
        }
        self.air.update(cx, |air, cx| air.clear(Source::Short, cx));
    }

    // Lets go of the last video too, as another one is open now.
    pub fn close_video(&mut self, cx: &mut Context<Self>) {
        if !self.is_shown {
            for slot in &self.slots {
                slot.view.update(cx, Short::close);
            }
        }
    }

    // For a press on the tab that is open already, and for somebody else.
    pub fn start_over(&mut self, cx: &mut Context<Self>) {
        self.drop_slots(cx);
        self.order = None;
        self.first = First::Unknown;
        self.at = 0;
        self.place = 0;
        self.strip = Strip::new();
        self.more = None;
        self.waits_for_more = false;
        self.goes_on = false;
        self.panel = PanelState::new();
        if self.is_shown {
            self.load_first(cx);
        }
        cx.notify();
    }

    fn drop_slots(&mut self, cx: &mut Context<Self>) {
        self.settle = None;
        self.other = None;
        for slot in self.slots.drain(..) {
            slot.view.update(cx, Short::close);
        }
    }

    fn on_visible(&mut self, is_visible: bool, cx: &mut Context<Self>) {
        self.is_visible = is_visible;
        if is_visible {
            // Like a video, it waits for the person to go on.
            if let Some(short) = self.current().filter(|_| self.is_shown).cloned() {
                short.update(cx, Short::show_again);
            }
        } else {
            self.goes_on = false;
            if self.is_shown {
                self.pause(cx);
            }
        }
    }

    pub fn pause(&mut self, cx: &mut Context<Self>) {
        if let Some(short) = self.current().filter(|short| short.read(cx).is_current()).cloned() {
            short.update(cx, |short, cx| short.set_playing(false, cx));
        }
    }

    fn is_playing(&self, cx: &Context<Self>) -> bool {
        self.current().is_some_and(|short| short.read(cx).is_playing())
    }

    // One step within the page. Returns whether there was one.
    pub fn go_back(&mut self, cx: &mut Context<Self>) -> bool {
        self.leave_panel(cx)
    }

    // Follows the back gesture, from 0 to 1.
    pub fn lean(&mut self, share: f32, cx: &mut Context<Self>) {
        if self.panel.sheet.is_open() {
            self.panel.sheet.lean(share);
            cx.notify();
        }
    }

    pub fn has_panel(&self) -> bool {
        self.panel.sheet.is_open()
    }

    fn load_first(&mut self, cx: &mut Context<Self>) {
        let youtube = self.backend.youtube.clone();
        let first = self.backend.run(async move { youtube.first_short().await });
        let load = cx.spawn(async move |this, cx| {
            let first: Result<(ShortLink, Found)> = first.await;
            let _ = this.update(cx, |this, cx| match first {
                Ok((link, short)) => this.start(link, Some(short), cx),
                Err(error) => {
                    log::log!(unless_offline(&error, Level::Error), "Shorts didn't load: {error:#}");
                    this.first = First::Failed;
                    cx.notify();
                }
            });
        });
        self.first = First::Loading { _load: load };
        cx.notify();
    }

    fn start(&mut self, link: ShortLink, about: Option<Found>, cx: &mut Context<Self>) {
        self.first = First::Known;
        self.order = Some(ShortsOrder::new(link.clone()));
        let slot = self.slot(0, 0, link, about, cx);
        self.slots.push(slot);
        if self.is_shown {
            self.enter(cx);
        }
    }

    fn enter(&mut self, cx: &mut Context<Self>) {
        self.skips = 0;
        if let Some(short) = self.current().cloned() {
            short.update(cx, Short::enter);
        }
        self.arrange(cx);
        self.fill_panel(cx);
        // It was still on its way when the person left the app.
        if !self.is_visible {
            self.pause(cx);
        }
        cx.notify();
    }

    // What the connection allows has changed.
    fn follow_limit(&mut self, cx: &mut Context<Self>) {
        let mut is_missing = false;
        for slot in &self.slots {
            is_missing |= slot.view.update(cx, Short::follow_limit);
        }
        if is_missing && self.is_shown {
            self.arrange(cx);
        }
    }

    fn slot(&self, index: usize, place: i32, link: ShortLink, about: Option<Found>, cx: &mut Context<Self>) -> Slot {
        let view = cx.new(|cx| Short::new(link, about, self.manner.clone(), cx));
        let events = cx.subscribe(&view, |this, view, event, cx| {
            let is_current = this.current() == Some(&view);
            match event {
                ShortEvent::Page(event) => cx.emit(event.clone()),
                ShortEvent::Loaded => this.arrange(cx),
                ShortEvent::Described if is_current => {
                    this.fill_panel(cx);
                    // The phone shows whose Short it is, too.
                    this.air.update(cx, |air, _| air.forget());
                    this.tell_system(cx);
                    cx.notify();
                }
                ShortEvent::Described => this.skip_hidden(&view, cx),
                ShortEvent::Open(panel) if is_current => this.open_panel(*panel, cx),
                ShortEvent::Jumped if is_current => this.air.update(cx, |air, _| air.forget()),
                ShortEvent::Dismissed if is_current => this.step(1, 0.0, cx),
                _ => {}
            }
        });
        let changes = cx.observe(&view, |this, view, cx| {
            if this.current() == Some(&view) {
                this.tell_system(cx);
            }
        });
        Slot { index, place, view, _events: events, _changes: changes }
    }

    // Only for one that would come next by itself. Whatever somebody opened stays, and so does one that shows already.
    fn skip_hidden(&mut self, view: &Entity<Short>, cx: &mut Context<Self>) {
        let Some(hiding) = &cx.global::<Tools>().tidy().hiding else { return };
        let Some(index) = self.slots.iter().find(|slot| &slot.view == view).map(|slot| slot.index) else { return };
        let is_hidden = view.read(cx).about.as_ref().is_some_and(|about| {
            hiding.hides(&Listed {
                title: &about.texts.plain_title,
                channel: Some(&about.channel_name),
                channel_id: Some(&about.channel_id),
                kind: ListedKind::Short,
                ..Listed::default()
            })
        });
        if !is_hidden || index <= self.at || self.other == Some(index) || self.skips >= MAX_SKIPS {
            return;
        }
        self.skips += 1;
        if let Some(order) = &mut self.order {
            order.skip(index);
        }
        // Those after it move up by one.
        self.slots.retain(|slot| {
            let stays = slot.index < index;
            if !stays {
                slot.view.update(cx, Short::close);
            }
            stays
        });
        self.arrange(cx);
    }

    fn slot_at(&self, index: usize) -> Option<&Slot> {
        self.slots.iter().find(|slot| slot.index == index)
    }

    fn current(&self) -> Option<&Entity<Short>> {
        self.slot_at(self.at).map(|slot| &slot.view)
    }

    // Makes the neighbours ready, and lets go of the rest. At most two Shorts have a video open: the current one, and the
    // one that is on its way in or out, or would come next.
    fn arrange(&mut self, cx: &mut Context<Self>) {
        let Some(order) = &self.order else { return };
        let before = order.short_before(self.at);
        let mut wanted = Vec::with_capacity(AHEAD + 2);
        wanted.extend(before.map(|index| (index, self.place - 1)));
        wanted.push((self.at, self.place));
        let mut last = self.at;
        for place in (self.place + 1..).take(AHEAD) {
            let Some(after) = order.short_after(last) else { break };
            wanted.push((after, place));
            last = after;
        }
        let next = wanted.iter().map(|(index, _)| *index).find(|index| *index > self.at);
        let other = self.other.or(next);
        self.slots.retain(|slot| {
            let is_wanted = Some(slot.index) == other || wanted.iter().any(|(index, _)| *index == slot.index);
            if !is_wanted {
                slot.view.update(cx, Short::close);
            }
            is_wanted
        });
        for (index, place) in wanted {
            if self.slot_at(index).is_none() {
                let Some(link) = self.order.as_ref().and_then(|order| order.short(index)).cloned() else { continue };
                let slot = self.slot(index, place, link, None, cx);
                self.slots.push(slot);
            }
        }
        self.slots.sort_by_key(|slot| slot.index);
        if self.is_shown {
            self.load_in_turn(other, cx);
        }
        self.ask_for_more(cx);
        cx.notify();
    }

    // The current one doesn't share the connection with those that come later.
    fn load_in_turn(&mut self, other: Option<usize>, cx: &mut Context<Self>) {
        let after = self.slots.iter().filter(|slot| slot.index > self.at).map(|slot| slot.index);
        let order: Vec<_> = [self.at].into_iter().chain(other).chain(after).collect();
        for slot in self.slots.iter().filter(|slot| slot.index != self.at && Some(slot.index) != other) {
            slot.view.update(cx, Short::close);
        }
        for index in order {
            let Some(view) = self.slot_at(index).map(|slot| slot.view.clone()) else { continue };
            let is_early = index == self.at || Some(index) == other;
            let is_prepared = view.update(cx, |short, cx| {
                short.prepare(cx);
                if is_early {
                    short.open(cx);
                }
                short.is_prepared()
            });
            if !is_prepared {
                break;
            }
        }
        // It decodes its first pictures on the graphics card that the current one is on.
        let clip = |index: usize| self.slot_at(index).map(|slot| slot.view.read(cx));
        if let (Some(current), Some(other)) = (clip(self.at), other.and_then(clip))
            && let (Some(current), Some(other)) = (&current.clip, &other.clip)
        {
            current.set_next(other);
        }
    }

    fn ask_for_more(&mut self, cx: &mut Context<Self>) {
        let Some(order) = &self.order else { return };
        let left = (self.at + 1..order.entries().len()).filter(|&index| order.short(index).is_some()).count();
        if self.more.is_some() || left > FEW || !self.is_shown {
            return;
        }
        let Some(token) = order.next().map(str::to_owned) else { return };
        let youtube = self.backend.youtube.clone();
        let batch = self.backend.run(async move { youtube.more_shorts(&token).await });
        self.more = Some(cx.spawn(async move |this, cx| {
            let batch = batch.await;
            let _ = this.update(cx, |this, cx| {
                this.more = None;
                let waited = take(&mut this.waits_for_more);
                match batch {
                    Ok(batch) => {
                        if let Some(order) = &mut this.order {
                            order.add(batch);
                        }
                        this.arrange(cx);
                        if waited {
                            this.step(1, 0.0, cx);
                        }
                    }
                    Err(error) => {
                        log::log!(unless_offline(&error, Level::Error), "more Shorts didn't load: {error:#}");
                        if waited {
                            cx.emit(PageEvent::Say(text::shorts::MORE_NOT_LOADED.get().into()));
                        }
                    }
                }
                cx.notify();
            });
        }));
    }

    fn follow(&mut self, target: &Target, cx: &mut Context<Self>) {
        if let Some(short) = self.current().cloned() {
            short.update(cx, |short, cx| short.follow(target, cx));
        }
    }

    fn render_first(&self, cx: &Context<Self>) -> Option<AnyElement> {
        let page = div().absolute().inset_0().text_color(white(1.0));
        match &self.first {
            First::Known => None,
            First::Unknown | First::Loading { .. } => {
                Some(page.child(Player::render_spinner(100.0)).into_any_element())
            }
            First::Failed => {
                let again = div()
                    .id("try-again")
                    .role(Role::Button)
                    .aria_label(text::common::TRY_AGAIN.get())
                    .occlude()
                    .tall(36.0)
                    .px_4()
                    .flex()
                    .items_center()
                    .rounded_full()
                    .bg(white(0.2))
                    .on_click(cx.listener(|this, _, _, cx| this.load_first(cx)))
                    .child(text::common::TRY_AGAIN.get());
                let words = page
                    .flex()
                    .flex_col()
                    .items_center()
                    .justify_center()
                    .gap_4()
                    .child(text::shorts::NOT_LOADED.get());
                Some(words.child(again).into_any_element())
            }
        }
    }

    fn render_bar(&mut self, _: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let button = |id: &'static str, icon: Icon, label: SharedString, event: PageEvent| {
            div()
                .id(id)
                .role(Role::Button)
                .aria_label(label)
                .occlude()
                .size(px(TOP_BAR))
                .flex()
                .items_center()
                .justify_center()
                .rounded_full()
                .lights_up_in(white(1.0))
                .child(icon.view(26.0, white(1.0)))
                .on_click(cx.listener(move |_, _, _, cx| cx.emit(event.clone())))
        };
        div()
            .size_full()
            .flex()
            .children(
                self.is_over.then(|| button("back", Icon::Back, text::common::BACK.get().into(), PageEvent::Leave)),
            )
            .child(div().flex_1())
            .child(button("search", Icon::SearchLight, word(Word::Search, cx), PageEvent::Search))
            .into_any_element()
    }
}

impl Render for ShortsPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.manner.set(manner(self.manner.get().speed, window));
        let height = space(window).height;
        let covered = self.panel.covers();
        if self.strip.is_moving() && !self.strip.is_held() {
            window.request_motion_frame();
        }
        let value = self.strip.value();
        let mut shorts = Vec::with_capacity(self.slots.len());
        for slot in &self.slots {
            #[expect(clippy::cast_precision_loss, reason = "nobody goes through that many")]
            let away = slot.place as f32 - value;
            if away.abs() < 1.0 {
                let covered = if slot.index == self.at { covered } else { 0.0 };
                let is_same = slot
                    .view
                    .update(cx, |short, _| replace(&mut short.covered, covered).to_bits() == covered.to_bits());
                let by = Move { shift: point(px(0.0), height * away), ..Move::default() };
                let is_covered = slot.index != self.at || self.has_panel();
                let short = unread(moved(filled_while(is_same, &slot.view), by), is_covered);
                shorts.push(div().absolute().inset_0().child(short).into_any_element());
            } else {
                // Its poster is there before a finger is.
                let poster = img(slot.view.read(cx).poster.clone()).size_0();
                shorts.push(div().absolute().size_0().overflow_hidden().child(poster).into_any_element());
            }
        }
        let waiting = self.waits_for_more.then(|| {
            let place = div().absolute().bottom_0().left_0().w_full().h(px(96.0)).text_color(white(1.0));
            place.child(Player::render_spinner(32.0))
        });
        let panel = self.render_panel(window, cx);
        let safe = window.insets().safe_area;
        let bar = div().absolute().top(safe.top).left(safe.left).right(safe.right).h(px(TOP_BAR));
        let page = div()
            .id("shorts")
            .relative()
            .size_full()
            .overflow_hidden()
            .on_scroll(cx.listener(|this, event: &ScrollEvent, _, cx| this.on_wheel(event, cx)))
            .when(!is_large(window), |page| page.bg(rgb(0x000000)).child(self.swipe_area(cx)))
            .children(shorts)
            .children(self.render_first(cx))
            .children(waiting)
            .when(covered < 1.0, |page| page.child(unread(bar.child(filled(&self.bar)), self.has_panel())))
            .children(panel);
        if !is_large(window) {
            return page.into_any_element();
        }
        // A finger can swipe beside it too.
        let column = div().absolute().top_0().bottom_0().left(left_of(window)).w(space(window).width).child(page);
        div().relative().size_full().bg(rgb(0x000000)).child(self.swipe_area(cx)).child(column).into_any_element()
    }
}

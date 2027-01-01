mod actions;
mod audio;
mod beside;
mod buttons;
mod captions;
mod dismiss;
mod layout;
mod menu;
mod mode;
mod on_air;
mod overlay;
mod panel;
mod remote;
mod seek_bar;
mod short_view;
mod sound;
mod strip;
mod wheel;

use std::mem::{replace, take};
use std::time::Duration;

use anyhow::Result;
use ferristube_backend::Hdr;
use ferristube_gpui_sys::SYSTEM;
use ferristube_innertube::{Short, ShortLink, ShortsOrder};
use ferristube_tidy::Listed;
use gpui::prelude::*;
use gpui::{
    AnyElement, App, Context, Div, Entity, EventEmitter, KeyDownEvent, Pixels, Point, ScrollEvent, Stateful,
    Subscription, Task, Window, anchored, deferred, div, px,
};
use log::Level;

use self::layout::{ARROW, ARROW_MARGIN, Layout, PanelStyle};
use self::mode::Mode;
use self::panel::PanelState;
use self::short_view::{ShortEvent, ShortView};
use self::sound::SoundView;
use self::wheel::Wheel;
use crate::backend::{Backend, unless_offline};
use crate::cards::{failure, spinner};
use crate::comments_view::{CommentsEvent, CommentsView};
use crate::extensions::Extensions;
use crate::icons::Icon;
use crate::motion::{SLIDE, Transition};
use crate::navigation::PageEvent;
use crate::placeholder::block;
use crate::player::{PlayerView, Zoom};
use crate::settings::Settings;
use crate::shortcuts::Shortcut;
use crate::theme::{Theme, black};
use crate::tooltip::tooltip;
use crate::watch_page::SaveMenu;

const GLIDE: Duration = Duration::from_millis(300);
const FEW: usize = 3;
// In a row, so that a filter that hides everything doesn't go through all Shorts there are.
const MAX_SKIPS: u8 = 10;

pub struct ShortsPage {
    backend: Backend,
    player: Entity<PlayerView>,
    is_open: bool,
    first: First,
    order: Option<ShortsOrder>,
    // The current Short in `order`, and how far below the first one it is.
    at: usize,
    position: i32,
    // The current one, the one that glides away, and the one that is ready to come next.
    slots: Vec<Slot>,
    glide: Transition,
    settle: Option<Task<()>>,
    // The current Short loads with the next frame, which knows its size.
    wants_load: bool,
    rows: u32,
    hdr: Hdr,
    more: Option<Task<()>>,
    waits_for_more: bool,
    skips: u8,
    wheel: Wheel,
    panel: PanelState,
    comments: Entity<CommentsView>,
    sound: Entity<SoundView>,
    save: Entity<SaveMenu>,
    save_at: Point<Pixels>,
    mode: Option<Mode>,
    // How much of the window is taken below the page.
    bar: f32,
    _subscriptions: [Subscription; 3],
}

// The Short that YouTube picks when nothing says where to start.
enum First {
    Known,
    Loading { _load: Task<()> },
    Failed,
}

struct Slot {
    index: usize,
    position: i32,
    view: Entity<ShortView>,
    _events: Subscription,
    _changes: Subscription,
}

impl EventEmitter<PageEvent> for ShortsPage {}

// The current Short plays, pauses or moves on.
pub struct ShortChanged;

impl EventEmitter<ShortChanged> for ShortsPage {}

impl ShortsPage {
    pub fn new(player: Entity<PlayerView>, cx: &mut Context<Self>) -> Self {
        let comments = cx.new(CommentsView::new);
        let sound = cx.new(SoundView::new);
        let save = cx.new(SaveMenu::new);
        let subscriptions = [
            cx.subscribe(&comments, |this, _, event, cx| match event {
                CommentsEvent::Open(target) => {
                    if let Some(short) = this.current().cloned() {
                        short.update(cx, |short, cx| short.follow(target, cx));
                    }
                }
                CommentsEvent::Notice(text) => cx.emit(PageEvent::Notice(text.clone())),
                CommentsEvent::Menu(menu) => cx.emit(PageEvent::Menu(menu.clone())),
                CommentsEvent::SignIn => this.pass(&PageEvent::SignIn, cx),
                CommentsEvent::Reveal(_) => {}
            }),
            cx.subscribe(&sound, |this, _, event: &PageEvent, cx| this.pass(event, cx)),
            cx.subscribe(&save, |this, _, event: &PageEvent, cx| this.pass(event, cx)),
        ];
        Self {
            backend: cx.global::<Backend>().clone(),
            player,
            is_open: false,
            first: First::Known,
            order: None,
            at: 0,
            position: 0,
            slots: Vec::new(),
            glide: Transition::at(0.0),
            settle: None,
            wants_load: false,
            rows: 0,
            hdr: Hdr::default(),
            more: None,
            waits_for_more: false,
            skips: 0,
            wheel: Wheel::default(),
            panel: PanelState::default(),
            comments,
            sound,
            save,
            save_at: Point::default(),
            mode: None,
            bar: 0.0,
            _subscriptions: subscriptions,
        }
    }

    // The Short that was left last goes on, with the ones after it.
    pub fn open(&mut self, link: Option<ShortLink>, cx: &mut Context<Self>) {
        if !self.is_open {
            self.is_open = true;
            let speed = cx.global::<Settings>().playback.speed;
            if speed != 1.0 {
                self.player.update(cx, |player, cx| player.set_speed(speed, cx));
            }
        }
        if link.is_some() && link.as_ref() == self.link() {
            if self.slots.is_empty() {
                self.show_current(cx);
            }
            return;
        }
        self.forget(cx);
        match link {
            Some(link) => self.start(link, None, cx),
            None => self.load_first(cx),
        }
    }

    pub fn leave(&mut self, cx: &mut Context<Self>) {
        if !self.is_open {
            return;
        }
        self.is_open = false;
        self.leave_mode(cx);
        self.drop_slots(cx);
        self.close_panel(cx);
        self.forget_panel(cx);
        self.save.update(cx, SaveMenu::close);
        self.waits_for_more = false;
        cx.notify();
    }

    pub fn leave_room(&mut self, bar: f32, cx: &mut Context<Self>) {
        if replace(&mut self.bar, bar) != bar {
            cx.notify();
        }
    }

    pub fn pause(&mut self, cx: &mut Context<Self>) {
        if let Some(short) = self.current().cloned() {
            short.update(cx, |short, cx| short.set_playing(false, cx));
        }
    }

    pub fn resume(&mut self, cx: &mut Context<Self>) {
        if let Some(short) = self.current().cloned() {
            short.update(cx, |short, cx| short.set_playing(true, cx));
        }
    }

    pub fn is_playing(&self, cx: &App) -> bool {
        self.current().is_some_and(|short| short.read(cx).is_playing())
    }

    // For another order, or for when someone else is signed in.
    pub fn forget(&mut self, cx: &mut Context<Self>) {
        self.drop_slots(cx);
        self.order = None;
        self.first = First::Known;
        self.at = 0;
        self.position = 0;
        self.more = None;
        self.waits_for_more = false;
        self.panel_changed(cx);
        cx.notify();
    }

    // The words around the Shorts. What plays goes on.
    pub fn reload(&mut self, cx: &mut Context<Self>) {
        self.panel.filled_for = None;
        for slot in &self.slots {
            slot.view.update(cx, ShortView::reload_about);
        }
    }

    fn drop_slots(&mut self, cx: &mut Context<Self>) {
        for slot in self.slots.drain(..) {
            slot.view.update(cx, ShortView::unload);
        }
        self.settle = None;
        self.glide = Transition::at(self.position as f32);
    }

    fn load_first(&mut self, cx: &mut Context<Self>) {
        let youtube = self.backend.youtube.clone();
        let first = self.backend.run(async move { youtube.first_short().await });
        let load = cx.spawn(async move |this, cx| {
            let first: Result<(ShortLink, Short)> = first.await;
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

    fn start(&mut self, link: ShortLink, about: Option<Short>, cx: &mut Context<Self>) {
        self.first = First::Known;
        self.order = Some(ShortsOrder::new(link.clone()));
        let slot = self.slot(0, 0, link, about, cx);
        self.slots.push(slot);
        self.enter(cx);
    }

    fn show_current(&mut self, cx: &mut Context<Self>) {
        let Some(link) = self.link().cloned() else { return };
        let slot = self.slot(self.at, self.position, link, None, cx);
        self.slots.push(slot);
        self.enter(cx);
    }

    fn enter(&mut self, cx: &mut Context<Self>) {
        self.wants_load = true;
        if let Some(short) = self.current().cloned() {
            short.update(cx, ShortView::enter);
        }
        self.ask_for_more(cx);
        self.panel_changed(cx);
        cx.notify();
    }

    fn slot(&self, index: usize, position: i32, link: ShortLink, about: Option<Short>, cx: &mut Context<Self>) -> Slot {
        let player = self.player.clone();
        // YouTube only suggests public ones. One that was opened from a link can be unlisted.
        let is_suggested = index > 0 || about.is_some();
        let view = cx.new(|cx| ShortView::new(link, about, is_suggested, player, cx));
        let events = cx.subscribe(&view, |this, view, event, cx| match event {
            ShortEvent::Page(event) => this.pass(event, cx),
            ShortEvent::Mode(window) => this.toggle_mode(*window, cx),
            ShortEvent::Dismissed if this.current() == Some(&view) => this.step(1, cx),
            ShortEvent::Dismissed => {}
            ShortEvent::Loaded => {
                this.introduce(cx);
                this.prepare_next(cx);
            }
            ShortEvent::Described if this.current() == Some(&view) => {
                this.fill_panel(cx);
                cx.notify();
            }
            ShortEvent::Described => this.skip_hidden(&view, cx),
            ShortEvent::Toggle(panel) => this.toggle_panel(*panel, cx),
            ShortEvent::Save(at) => {
                this.save_at = *at;
                let video_id = view.read(cx).link.video_id.clone();
                this.save.update(cx, |save, cx| save.open(video_id, cx));
                cx.notify();
            }
        });
        let changes = cx.observe(&view, |this, view, cx| {
            if this.current() == Some(&view) {
                cx.emit(ShortChanged);
            }
        });
        Slot { index, position, view, _events: events, _changes: changes }
    }

    fn pass(&mut self, event: &PageEvent, cx: &mut Context<Self>) {
        // The menu to sign in with belongs to the top bar.
        if matches!(event, PageEvent::SignIn) {
            self.leave_mode(cx);
        }
        cx.emit(event.clone());
    }

    // Only for one that would come next by itself. Whatever somebody opened stays.
    fn skip_hidden(&mut self, view: &Entity<ShortView>, cx: &mut Context<Self>) {
        let Some(hiding) = &cx.global::<Extensions>().tidy().hiding else { return };
        let Some(index) = self.slots.iter().find(|slot| &slot.view == view).map(|slot| slot.index) else { return };
        let is_hidden = view.read(cx).about.as_ref().is_some_and(|about| {
            hiding.hides(&Listed {
                title: &about.texts.plain_title,
                channel: Some(&about.channel_name),
                channel_id: Some(&about.channel_id),
                ..Listed::default()
            })
        });
        if !is_hidden || index <= self.at || self.skips >= MAX_SKIPS {
            return;
        }
        self.skips += 1;
        if let Some(order) = &mut self.order {
            order.skip(index);
        }
        view.update(cx, ShortView::unload);
        self.slots.retain(|slot| slot.index != index);
        self.ask_for_more(cx);
        self.prepare_next(cx);
        cx.notify();
    }

    fn slot_at(&self, index: usize) -> Option<&Slot> {
        self.slots.iter().find(|slot| slot.index == index)
    }

    fn current(&self) -> Option<&Entity<ShortView>> {
        self.slot_at(self.at).map(|slot| &slot.view)
    }

    // Which Short it is, also after the page was left.
    pub fn link(&self) -> Option<&ShortLink> {
        self.order.as_ref()?.short(self.at)
    }

    pub fn title<'a>(&self, cx: &'a App) -> Option<&'a str> {
        let short = self.current()?.read(cx);
        let title = short.about.as_ref().map(|about| about.texts.plain_title.as_ref());
        if short.is_title_covered(cx) { Some("Short") } else { title }
    }

    fn is_title_covered(&self, cx: &App) -> bool {
        self.current().is_some_and(|short| short.read(cx).is_title_covered(cx))
    }

    fn panel_changed(&mut self, cx: &mut Context<Self>) {
        self.save.update(cx, SaveMenu::close);
        self.fill_panel(cx);
    }

    pub fn step(&mut self, direction: i32, cx: &mut Context<Self>) {
        let Some(order) = &self.order else { return };
        let target = if direction > 0 { order.short_after(self.at) } else { order.short_before(self.at) };
        self.waits_for_more = false;
        let Some(target) = target else {
            if direction > 0 && order.next().is_some() {
                self.waits_for_more = true;
                self.ask_for_more(cx);
                cx.notify();
            }
            return;
        };
        let was_gliding = self.glide.is_running();
        if let Some(short) = self.current().cloned() {
            short.update(cx, ShortView::leave);
        }
        let left = self.at;
        self.at = target;
        self.skips = 0;
        self.position += direction;
        // Only the one that comes and the one that goes may hold a video.
        for slot in self.slots.iter().filter(|slot| slot.index != target && slot.index != left) {
            slot.view.update(cx, ShortView::unload);
        }
        if self.slot_at(target).is_none() {
            let Some(link) = self.link().cloned() else { return };
            let slot = self.slot(target, self.position, link, None, cx);
            self.slots.push(slot);
        }
        self.enter(cx);
        // Passing by several quickly doesn't ask YouTube for each of them.
        self.wants_load = !was_gliding;
        if cx.reduce_motion() {
            self.glide = Transition::at(self.position as f32);
            self.on_arrived(cx);
            return;
        }
        self.glide.go(self.position as f32, GLIDE, SLIDE);
        self.settle = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(GLIDE).await;
            let _ = this.update(cx, Self::on_arrived);
        }));
    }

    fn on_arrived(&mut self, cx: &mut Context<Self>) {
        self.settle = None;
        let after = self.order.as_ref().and_then(|order| order.short_after(self.at));
        let at = self.at;
        self.slots.retain(|slot| slot.index == at || Some(slot.index) == after);
        if let Some(slot) = after.and_then(|after| self.slot_at(after)) {
            slot.view.update(cx, ShortView::rewind);
        }
        self.wants_load = true;
        self.prepare_next(cx);
        cx.notify();
    }

    // Loads one Short ahead, once the current one doesn't need the connection as much.
    fn prepare_next(&mut self, cx: &mut Context<Self>) {
        if !self.is_open || self.settle.is_some() || !self.current().is_some_and(|short| short.read(cx).has_settled()) {
            return;
        }
        let Some(order) = &self.order else { return };
        let Some(after) = order.short_after(self.at) else { return };
        if self.slot_at(after).is_none() {
            let Some(link) = order.short(after).cloned() else { return };
            let slot = self.slot(after, self.position + 1, link, None, cx);
            self.slots.push(slot);
        }
        let (rows, hdr) = (self.rows, self.hdr);
        if let Some(slot) = self.slot_at(after).filter(|slot| !slot.view.read(cx).has_settled()) {
            slot.view.update(cx, |short, cx| short.load(rows, hdr, cx));
        }
        self.introduce(cx);
    }

    // The next Short decodes its first picture on the graphics card that the current one is on.
    fn introduce(&self, cx: &App) {
        let next = self.slots.iter().find(|slot| slot.index > self.at);
        if let (Some(current), Some(next)) = (self.current(), next)
            && let (Some(current), Some(next)) = (&current.read(cx).clip, &next.view.read(cx).clip)
        {
            current.set_next(next);
        }
    }

    fn ask_for_more(&mut self, cx: &mut Context<Self>) {
        let Some(order) = &self.order else { return };
        let left = (self.at + 1..order.entries().len()).filter(|&index| order.short(index).is_some()).count();
        if self.more.is_some() || left > FEW {
            return;
        }
        let Some(token) = order.next().map(str::to_owned) else { return };
        let youtube = self.backend.youtube.clone();
        let batch = self.backend.run(async move { youtube.more_shorts(&token).await });
        self.more = Some(cx.spawn(async move |this, cx| {
            let batch = batch.await;
            let _ = this.update(cx, |this, cx| {
                this.more = None;
                match batch {
                    Ok(batch) => {
                        if let Some(order) = &mut this.order {
                            order.add(batch);
                        }
                        if take(&mut this.waits_for_more) {
                            this.step(1, cx);
                        } else {
                            this.ask_for_more(cx);
                        }
                        this.prepare_next(cx);
                    }
                    Err(error) => {
                        log::log!(unless_offline(&error, Level::Error), "more Shorts didn't load: {error:#}");
                        if take(&mut this.waits_for_more) {
                            cx.emit(PageEvent::Notice("More Shorts didn't load. Try again.".into()));
                        }
                    }
                }
                cx.notify();
            });
        }));
    }

    // Returns false for keys that it doesn't use.
    pub fn on_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let (key, modifiers) = (event.keystroke.key.as_str(), event.keystroke.modifiers);
        let is_plain = !modifiers.alt && !modifiers.platform && !modifiers.control;
        if is_plain && self.player.update(cx, |player, cx| player.on_volume_key(key, cx)) {
            return true;
        }
        let shortcut = Shortcut::in_shorts(&event.keystroke);
        let direction = match shortcut {
            Some(Shortcut::NextShort) => 1,
            Some(Shortcut::PreviousShort) => -1,
            _ => 0,
        };
        if direction != 0 {
            // A key that is held down goes on once the page has arrived.
            if !(event.is_held && self.glide.is_running()) {
                self.step(direction, cx);
            }
            return true;
        }
        let Some(shortcut) = shortcut else { return false };
        match shortcut {
            Shortcut::Close if self.save.read(cx).is_open() => self.save.update(cx, SaveMenu::close),
            Shortcut::FullScreen if !event.is_held => self.toggle_full_screen(window, cx),
            Shortcut::FullScreen => {}
            _ => {
                let is_used = self
                    .current()
                    .cloned()
                    .is_some_and(|short| short.update(cx, |short, cx| short.on_key(shortcut, event, cx)));
                match shortcut {
                    _ if is_used => {}
                    Shortcut::Close if self.close_panel(cx) => {}
                    Shortcut::Close if window.is_fullscreen() => self.toggle_full_screen(window, cx),
                    Shortcut::Close if self.is_in_mode() => self.leave_mode(cx),
                    _ => return false,
                }
            }
        }
        true
    }

    fn toggle_full_screen(&self, window: &mut Window, cx: &mut App) {
        if self.current().is_some() {
            Zoom::toggle(window, cx);
        } else {
            window.toggle_fullscreen();
        }
    }

    fn on_wheel(&mut self, event: &ScrollEvent, _: &mut Window, cx: &mut Context<Self>) {
        let direction = self.wheel.turn(event.delta);
        if direction != 0 {
            self.step(direction, cx);
        }
    }

    fn render_arrows(&self, cx: &Context<Self>) -> Option<Div> {
        let order = self.order.as_ref()?;
        let theme = cx.global::<Theme>();
        let has_next = order.short_after(self.at).is_some() || order.next().is_some();
        let arrow =
            |id: &'static str, icon: Icon, tip: &'static str, direction: i32, is_there: bool| -> Stateful<Div> {
                let (hover, pressed) = (theme.chip_hover, theme.text.opacity(0.3));
                div().id(id).size(px(ARROW)).when(is_there, |arrow| {
                    arrow
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded_full()
                        .bg(theme.chip)
                        .cursor_pointer()
                        .hover(move |style| style.bg(hover))
                        .active(move |style| style.bg(pressed))
                        .tooltip(tooltip(tip))
                        .child(icon.view(24.0, theme.text))
                        .on_click(cx.listener(move |this, _, window, cx| {
                            window.focus(&this.player.read(cx).focus.clone(), cx);
                            this.step(direction, cx);
                        }))
                })
            };
        Some(
            div()
                .absolute()
                .right(px(ARROW_MARGIN))
                .top_0()
                .bottom_0()
                .flex()
                .flex_col()
                .justify_center()
                .gap_4()
                .child(arrow("previous-short", Icon::Up, "Previous Short", -1, order.short_before(self.at).is_some()))
                .child(arrow("next-short", Icon::Down, "Next Short", 1, has_next)),
        )
    }

    fn render_save_menu(&self, cx: &Context<Self>) -> Option<AnyElement> {
        self.save.read(cx).look(cx)?;
        let menu = anchored().position(self.save_at).snap_to_window_with_margin(px(8.0)).child(self.save.clone());
        Some(deferred(menu).into_any_element())
    }
}

impl Render for ShortsPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let widened = self.follow_panel(window, cx);
        let layout = Layout::new(self.is_in_mode(), widened, self.bar, window, cx);
        (self.rows, self.hdr) = (layout.frame.rows, layout.frame.hdr);
        if take(&mut self.wants_load)
            && let Some(short) = self.current().cloned()
        {
            short.update(cx, |short, cx| short.load(layout.frame.rows, layout.frame.hdr, cx));
        }
        // As a sheet, it would show for a moment before the window has room beside the video.
        let is_early = layout.panel == PanelStyle::Sheet
            && widened.is_some()
            && self.mode.as_ref().is_some_and(|mode| mode.beside.is_growing());
        let look = self.panel.presence.look(cx);
        let panel = look.filter(|_| !is_early);
        let opened = panel.map_or(0.0, |look| look.value);
        let is_gliding = self.glide.is_running();
        if is_gliding || look.is_some_and(|look| look.is_running || is_early) {
            window.request_animation_frame();
        }
        let left = layout.left(opened);
        let step = layout.frame.height + layout.spacing;
        let is_mouse_still = self.is_mouse_still();
        let mut shorts = Vec::with_capacity(self.slots.len());
        for slot in &self.slots {
            let top = layout.top + (slot.position as f32 - self.glide.value()) * step;
            if top < layout.height && top + layout.frame.height > 0.0 {
                slot.view.update(cx, |short, _| {
                    short.frame = layout.frame;
                    short.is_gliding = is_gliding;
                    short.is_mouse_still = is_mouse_still;
                    short.covered = if layout.panel == PanelStyle::Sheet { opened } else { 0.0 };
                });
                shorts.push(div().absolute().left(px(left)).top(px(top)).child(slot.view.clone()));
            }
        }
        let strip = self.render_strip(window, cx);
        let theme = cx.global::<Theme>();
        let message = match &self.first {
            First::Known => None,
            First::Loading { .. } => None,
            First::Failed => Some(failure("Shorts didn't load.", theme, cx, Self::load_first).into_any_element()),
        };
        let message =
            message.map(|message| div().absolute().inset_0().flex().items_center().justify_center().child(message));
        let first = matches!(self.first, First::Loading { .. }).then(|| {
            let frame = block(layout.frame.width, layout.frame.height, layout.frame.radius, theme);
            frame.absolute().left(px(left)).top(px(layout.top))
        });
        let waiting = self
            .waits_for_more
            .then(|| div().absolute().bottom_2().w_full().flex().justify_center().child(spinner(theme)));
        let has_arrows = layout.has_arrows(self.panel.presence.is_shown());
        let arrows = has_arrows.then(|| self.render_arrows(cx)).flatten();
        let mode =
            (SYSTEM.reshapes_windows && has_arrows && !window.is_fullscreen()).then(|| Self::render_mode_button(cx));
        let room = (widened.is_some() && layout.panel == PanelStyle::Column).then(|| {
            let room = div().absolute().top(px(layout.panel_top)).left(px(layout.panel_left()));
            room.w(px(layout.panel_width)).h(px(layout.panel_height)).bg(theme.background)
        });
        let content = div()
            .relative()
            .flex_1()
            .min_h_0()
            .overflow_hidden()
            .when(layout.frame.is_edge_to_edge, |content| content.bg(black(1.0)))
            .children(room)
            .children(first)
            .children(shorts)
            .children(message)
            .children(waiting)
            .children(arrows)
            .children(mode)
            .children(panel.map(|look| self.render_panel(look, &layout, cx)))
            .children(self.render_save_menu(cx));
        div()
            .id("shorts")
            .size_full()
            .flex()
            .flex_col()
            .on_scroll(cx.listener(Self::on_wheel))
            .children(strip)
            .child(content)
    }
}

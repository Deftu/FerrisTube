mod add_videos;
mod changes;
mod description;
mod find;
mod header;
mod kept;
mod menus;
mod row;

use std::cell::{Cell, RefCell};
use std::collections::HashSet;
use std::mem::take;
use std::rc::Rc;
use std::time::{Duration, Instant};

use anyhow::Result;
use ferristube_account::Identity;
use ferristube_innertube::{Chip, HiddenVideos, NoPlaylist, Playlist, Privacy};
use gpui::prelude::*;
use gpui::{
    AnyElement, ClickEvent, Context, Div, Entity, EventEmitter, FocusHandle, FontWeight, KeyDownEvent, ListAlignment,
    ListState, Pixels, Point, ScrollEvent, ScrollHandle, SharedString, Subscription, Task, Window, anchored, deferred,
    div, list, point, px,
};
use log::Level;

use self::add_videos::{AddEvent, AddVideos};
use self::changes::{Changes, Request, Step, Words};
use self::description::Summary;
use self::header::Header;
use self::kept::Kept;
use self::row::{ROW, Row};
use crate::autoscroll::Scroller;
use crate::backend::{Backend, unless_offline};
use crate::buttons::chip_colors;
use crate::cards::{failure, notice, spinner};
use crate::confirm::Confirm;
use crate::extensions::Extensions;
use crate::form::focusable;
use crate::guide::page_width;
use crate::icons::Icon;
use crate::library::changes_of_playlist;
use crate::motion::paced;
use crate::navigation::{PageEvent, Place};
use crate::page_direction::before_end;
use crate::page_menu::PageMenu;
use crate::playlist_form::{FormEvent, PlaylistForm};
use crate::row_drag::{DragWatch, RowDrag};
use crate::scrollbar::page_scrollbar;
use crate::share_dialog::ShareDialog;
use crate::theme::Theme;
use crate::watch_page::{SaveMenu, StartShuffled};

const MARGIN: f32 = 24.0;
const PANEL: f32 = 360.0;
const PANEL_RADIUS: f32 = 16.0;
// How far down the panel its colour starts to fade, on a dark page.
const FADE_FROM: f32 = 0.33;
const PANEL_FROM: f32 = 960.0;
// Between the panel and the pictures.
const LEFT: f32 = 36.0;
// Room for the handles is a part of it.
const LEFT_WITH_HANDLES: f32 = 8.0;
const RIGHT: f32 = 22.0;
// How much lower than the panel the first row starts.
const DROP: f32 = 16.0;
const OVERDRAW: f32 = 400.0;
const LOAD_AHEAD: usize = 10;
// A little longer than any row glides.
const MOVING: Duration = Duration::from_millis(250);

pub struct PlaylistPage {
    backend: Backend,
    id: String,
    // Whose page this is. Changes only go out for them.
    who: Option<Identity>,
    // In another order than the playlist's own.
    params: Option<String>,
    header: Option<Header>,
    rows: Vec<Row>,
    list: ListState,
    panel: ScrollHandle,
    next: Option<String>,
    has_failed: bool,
    // YouTube says that there is no such playlist.
    is_missing: bool,
    is_description_open: bool,
    summary: RefCell<Option<Summary>>,
    load: Option<Task<()>>,
    visit: usize,
    seen_changes: u64,
    changes: Changes,
    removed: usize,
    // Set while the page hasn't loaded far enough to show it there.
    moved_to_end: Option<String>,
    marked_order: Option<usize>,
    filters: Vec<Chip>,
    // Nothing for the whole list.
    filter: Option<usize>,
    hidden: Option<HiddenVideos>,
    focus: FocusHandle,
    // The row that the keys are about.
    focused: usize,
    drag: Option<RowDrag>,
    is_pressed: Rc<Cell<bool>>,
    // How far the mouse carried the row that it just let go of.
    carried: Option<f32>,
    moving_until: Option<Instant>,
    menu: Entity<PageMenu>,
    save: Entity<SaveMenu>,
    save_position: Point<Pixels>,
    form: Entity<PlaylistForm>,
    confirm: Entity<Confirm>,
    share: Entity<ShareDialog>,
    add: Entity<AddVideos>,
    // Whether the page misses videos that were added.
    has_added: bool,
    // The ones left last come last.
    kept: Vec<Kept>,
    _subscriptions: [Subscription; 7],
}

impl EventEmitter<PageEvent> for PlaylistPage {}

fn new_list() -> ListState {
    ListState::new(0, ListAlignment::Top, px(OVERDRAW))
}

impl PlaylistPage {
    pub fn new(cx: &mut Context<Self>) -> Self {
        let (save, form) = (cx.new(SaveMenu::new), cx.new(PlaylistForm::new));
        let (share, add) = (cx.new(ShareDialog::new), cx.new(AddVideos::new));
        let subscriptions = [
            Extensions::redraw_with_brandings(cx),
            cx.subscribe(&save, |_, _, event: &PageEvent, cx| cx.emit(event.clone())),
            cx.observe(&save, |_, _, cx| cx.notify()),
            cx.subscribe(&share, |_, _, event: &PageEvent, cx| cx.emit(event.clone())),
            cx.observe(&share, |_, _, cx| cx.notify()),
            cx.subscribe(&add, |this, _, event: &AddEvent, cx| match event {
                AddEvent::Add { video_id, title } => this.add_video(video_id, title, cx),
                AddEvent::Closed => this.show_added(cx),
            }),
            cx.subscribe(&form, |this, _, event: &FormEvent, cx| {
                if let FormEvent::Changed(change) = event {
                    let words = Words { subject: "playlist", done: "changed", success: None };
                    this.change(Step::Details(change.clone()), Request::Details(change.clone()), words, cx);
                }
            }),
        ];
        Self {
            backend: cx.global::<Backend>().clone(),
            id: String::new(),
            who: None,
            params: None,
            header: None,
            rows: Vec::new(),
            list: new_list(),
            panel: ScrollHandle::new(),
            next: None,
            has_failed: false,
            is_missing: false,
            is_description_open: false,
            summary: RefCell::default(),
            load: None,
            visit: 0,
            seen_changes: 0,
            changes: Changes::default(),
            removed: 0,
            moved_to_end: None,
            marked_order: None,
            filters: Vec::new(),
            filter: None,
            hidden: None,
            focus: cx.focus_handle().tab_index(0).tab_stop(true),
            focused: 0,
            drag: None,
            is_pressed: Rc::default(),
            carried: None,
            moving_until: None,
            menu: cx.new(PageMenu::new),
            save,
            save_position: Point::default(),
            form,
            confirm: cx.new(Confirm::new),
            share,
            add,
            has_added: false,
            kept: Vec::new(),
            _subscriptions: subscriptions,
        }
    }

    // Keeps what is already there if the same one is opened again, unless a playlist changed meanwhile.
    pub fn open(&mut self, id: String, cx: &mut Context<Self>) {
        let is_old = self.header.is_some() && self.seen_changes != changes_of_playlist(&self.id, cx);
        if self.id != id || is_old {
            if !is_old {
                self.keep();
            }
            self.clear(cx);
            self.params = None;
            self.id = id;
            self.take_kept(cx);
        }
        if self.header.is_none() && self.load.is_none() {
            self.load(cx);
        }
        cx.notify();
    }

    // For when someone else is signed in, or nobody.
    pub fn forget(&mut self, cx: &mut Context<Self>) {
        self.clear(cx);
        self.kept.clear();
        self.params = None;
        self.id.clear();
        if self.drop_unsent() {
            let text = "Some changes to a playlist weren't sent, because someone else is signed in now.";
            cx.emit(PageEvent::Notice(text.into()));
        }
    }

    // Changes that are on their way still go out.
    pub fn drop_page(&mut self, cx: &mut Context<Self>) {
        self.clear(cx);
        self.kept.clear();
    }

    fn reload(&mut self, cx: &mut Context<Self>) {
        self.clear(cx);
        self.load(cx);
    }

    fn clear(&mut self, cx: &mut Context<Self>) {
        self.visit += 1;
        self.has_added = false;
        self.add.update(cx, AddVideos::dismiss);
        self.cancel_drag();
        self.header = None;
        self.rows.clear();
        self.list.reset(0);
        self.next = None;
        self.has_failed = false;
        self.is_missing = false;
        self.is_description_open = false;
        self.load = None;
        self.removed = 0;
        self.moved_to_end = None;
        self.marked_order = None;
        self.filters.clear();
        self.filter = None;
        self.hidden = None;
        self.focused = 0;
        self.menu.update(cx, PageMenu::drop_entries);
        self.save.update(cx, SaveMenu::close);
        self.form.update(cx, PlaylistForm::dismiss);
        self.confirm.update(cx, Confirm::drop_question);
    }

    pub fn title(&self) -> Option<&str> {
        self.header.as_ref().map(|header| header.title.as_ref())
    }

    // Whether not everyone can find it. A list of the person's own that doesn't say so may be private.
    pub fn is_personal(&self) -> bool {
        let rights = self.header.as_ref().map(|header| &header.rights);
        rights.is_some_and(|rights| match rights.privacy {
            Some(privacy) => privacy != Privacy::Public,
            None => rights.can_edit,
        })
    }

    pub fn scroller(&self) -> Option<Scroller> {
        self.header.is_some().then(|| Scroller::List(self.list.clone()))
    }

    fn load(&mut self, cx: &mut Context<Self>) {
        let first = self.filter.filter(|_| self.rows.is_empty());
        let first = first.and_then(|index| self.filters.get(index)?.token.clone());
        let next = self.next.clone().or(first);
        let (youtube, id) = (self.backend.youtube.clone(), self.id.clone());
        if next.is_none() {
            self.who = youtube.account().identity();
            self.seen_changes = changes_of_playlist(&self.id, cx);
        }
        let params = self.params.clone();
        let playlist = self.backend.run(async move {
            match next {
                Some(token) => youtube.more_playlist(&id, &token).await,
                None => youtube.playlist(&id, params.as_deref()).await,
            }
        });
        self.has_failed = false;
        self.is_missing = false;
        self.load = Some(cx.spawn(async move |this, cx| {
            let playlist = playlist.await;
            let _ = this.update(cx, |this, cx| this.receive(playlist, cx));
        }));
        cx.notify();
    }

    fn receive(&mut self, playlist: Result<Playlist>, cx: &mut Context<Self>) {
        self.load = None;
        match playlist {
            Ok(mut playlist) => {
                let mut videos = take(&mut playlist.videos);
                // A page without videos that still points to another one would load forever.
                self.next = playlist.next.take().filter(|_| !videos.is_empty());
                if self.header.is_none() {
                    self.filters = take(&mut playlist.filters);
                    self.hidden = playlist.hidden.take();
                    self.header = Some(playlist.into());
                    // The header and what is below the videos are rows too.
                    self.list.reset(2);
                }
                // What moved or left on this page also moves the pages after it.
                let known: HashSet<_> = self.rows.iter().filter_map(|row| row.edits.set_id.as_deref()).collect();
                videos.retain(|video| video.edits.set_id.as_deref().is_none_or(|set_id| !known.contains(set_id)));
                if self.next.is_none() {
                    self.moved_to_end = None;
                }
                let (id, first) = (SharedString::from(self.id.clone()), self.rows.len());
                self.rows.extend(videos.into_iter().map(|video| Row::new(video, id.clone())));
                self.list.splice(first + 1..first + 1, self.rows.len() - first);
            }
            Err(error) if error.is::<NoPlaylist>() => {
                log::info!("there is no such playlist: {error}");
                self.is_missing = true;
            }
            Err(error) => {
                log::log!(unless_offline(&error, Level::Error), "the playlist didn't load: {error:#}");
                self.has_failed = true;
            }
        }
        cx.notify();
    }

    // The header stays while the other videos load.
    fn choose_filter(&mut self, index: usize, cx: &mut Context<Self>) {
        let is_whole = self.filters.get(index).is_none_or(|filter| filter.token.is_none());
        for (place, filter) in self.filters.iter_mut().enumerate() {
            filter.is_selected = place == index;
        }
        self.filter = (!is_whole).then_some(index);
        self.visit += 1;
        self.cancel_drag();
        self.rows.clear();
        self.list.reset(2);
        self.next = None;
        self.removed = 0;
        self.moved_to_end = None;
        self.focused = 0;
        self.load(cx);
    }

    fn show_hidden(&mut self, cx: &mut Context<Self>) {
        if let Some(hidden) = self.hidden.take() {
            self.params = Some(hidden.params);
            self.reload(cx);
        }
    }

    fn render_filters(&self, theme: &Theme, cx: &Context<Self>) -> Option<Div> {
        let chips = self.filters.iter().enumerate().map(|(index, filter)| {
            let hover = theme.chip_hover;
            let chip = focusable(("playlist-filter", index), theme)
                .h(px(32.0))
                .px_3()
                .flex()
                .flex_none()
                .items_center()
                .rounded(px(8.0))
                .text_size(px(14.0))
                .font_weight(FontWeight::MEDIUM)
                .aria_selected(filter.is_selected)
                .child(filter.name.clone())
                .when(!filter.is_selected, |chip| {
                    chip.hover(move |style| style.bg(hover))
                        .on_click(cx.listener(move |this, _, _, cx| this.choose_filter(index, cx)))
                });
            chip_colors(chip, index, filter.is_selected, theme)
        });
        (!self.filters.is_empty()).then(|| div().flex().flex_wrap().gap_3().px_3().pb_3().children(chips))
    }

    fn render_hidden(&self, theme: &Theme, cx: &Context<Self>) -> Option<Div> {
        let hidden = self.hidden.as_ref()?;
        let show = focusable("show-hidden", theme)
            .flex_none()
            .px_2()
            .rounded(px(4.0))
            .text_color(theme.link)
            .font_weight(FontWeight::MEDIUM)
            .hover(|style| style.underline())
            .child("Show")
            .on_click(cx.listener(|this, _, _, cx| this.show_hidden(cx)));
        let text = div().min_w_0().text_color(theme.text_secondary).child(hidden.text.clone());
        let line = div().flex().items_center().gap_2().px_3().pb_3().text_size(px(14.0)).line_height(px(20.0));
        Some(line.child(Icon::Info.view(20.0, theme.text_secondary)).child(text).child(show))
    }

    fn count_again(&mut self) {
        if let Some(header) = &mut self.header {
            header.count_removed(self.removed);
        }
    }

    fn play_all(&mut self, cx: &mut Context<Self>) {
        if let Some(row) = self.rows.first() {
            cx.emit(PageEvent::Go(row.subject.place()));
        }
    }

    fn shuffle(&mut self, cx: &mut Context<Self>) {
        let Some(step) = self.header.as_ref().and_then(|header| header.shuffle.clone()) else { return };
        let (video_id, playlist) = (step.video_id.clone(), step.playlist.clone());
        let place = Place::Video { video_id, start: 0.0, playlist, comment: None };
        cx.set_global(StartShuffled(step));
        cx.emit(PageEvent::Go(place));
    }

    fn keep_moving(&mut self) {
        self.moving_until = Some(Instant::now() + paced(MOVING));
    }

    // Where the first video is in the window, even if it's scrolled away.
    fn first_top(&self) -> Option<f32> {
        let index = self.list.logical_scroll_top().item_ix.max(1);
        let bounds = self.list.bounds_for_item(index)?;
        Some(f32::from(bounds.top()) - (index - 1) as f32 * ROW)
    }

    fn start_drag(&mut self, index: usize, pointer: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(top) = self.first_top().filter(|_| !self.is_deleting()) else { return };
        window.focus(&self.focus, cx);
        self.focused = index;
        self.drag = Some(RowDrag::new(index, f32::from(pointer.y) - top - index as f32 * ROW, pointer));
        self.is_pressed.set(true);
        cx.notify();
    }

    fn drag_to(&mut self, pointer: Point<Pixels>, cx: &mut Context<Self>) {
        if self.drag.as_mut().is_some_and(|drag| drag.pull(pointer)) {
            self.aim_drag(cx);
            cx.notify();
        }
    }

    fn aim_drag(&mut self, cx: &mut Context<Self>) {
        let (Some(first), Some(drag)) = (self.first_top(), &mut self.drag) else { return };
        let place = ((drag.top() - first) / ROW).round().clamp(0.0, self.rows.len().saturating_sub(1) as f32);
        if drag.to != place as usize {
            drag.to = place as usize;
            self.make_room(cx);
        }
    }

    fn scroll_by_drag(&mut self, window: &Window, cx: &mut Context<Self>) {
        let bounds = self.list.viewport_bounds();
        let Some(step) = self.drag.as_mut().filter(|drag| drag.has_moved).map(|drag| drag.scroll_step(bounds)) else {
            return;
        };
        let before = self.list.scroll_px_offset_for_scrollbar();
        if step == 0.0 {
            return;
        }
        self.list.scroll_by(px(step));
        if self.list.scroll_px_offset_for_scrollbar() != before {
            self.aim_drag(cx);
        }
        // More may load at the end.
        window.request_animation_frame();
    }

    fn end_drag(&mut self, cx: &mut Context<Self>) {
        self.is_pressed.set(false);
        let first = self.first_top();
        let Some(drag) = self.drag.take().filter(|drag| drag.has_moved) else { return };
        let (from, to) = (drag.from, drag.to);
        if let Some(first) = first {
            self.carried = Some(drag.top() - first - from as f32 * ROW);
        }
        if from == to {
            self.move_row(from, to, cx);
        } else {
            self.move_to(from, to, cx);
        }
        self.carried = None;
        cx.notify();
    }

    fn cancel_drag(&mut self) {
        self.is_pressed.set(false);
        if self.drag.take().is_some_and(|drag| drag.has_moved) {
            self.close_gap();
        }
    }

    fn focus_row(&mut self, index: usize, cx: &mut Context<Self>) {
        self.focused = index.min(self.rows.len().saturating_sub(1));
        // Rows that were never drawn have a guessed height, so the last one could stay half hidden.
        if self.focused + 1 == self.rows.len() {
            self.list.scroll_to_end();
        } else {
            self.list.scroll_to_reveal_item(self.focused + 1);
        }
        cx.notify();
    }

    fn on_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let modifiers = event.keystroke.modifiers;
        let key = event.keystroke.key.as_str();
        if modifiers.control || modifiers.platform || !self.focus.is_focused(window) || self.rows.is_empty() {
            return;
        }
        if self.drag.is_some() {
            if key == "escape" {
                self.cancel_drag();
                cx.notify();
            }
            return cx.stop_propagation();
        }
        let focused = self.focused;
        let page = (f32::from(self.list.viewport_bounds().size.height) / ROW) as usize;
        match key {
            "up" | "down" if modifiers.alt => {
                let to = if key == "up" { focused.saturating_sub(1) } else { focused + 1 };
                if to < self.rows.len() && self.can_reorder(&self.rows[focused]) {
                    self.move_to(focused, to, cx);
                    self.focus_row(to, cx);
                }
            }
            _ if modifiers.alt => return,
            "menu" | "f10" if key == "menu" || modifiers.shift => {
                if let Some(bounds) = self.list.bounds_for_item(focused + 1) {
                    let position = point(before_end(bounds, px(RIGHT + 32.0), cx), bounds.top() + px(32.0));
                    self.open_row_menu(focused, position, window, cx);
                }
            }
            _ if modifiers.shift => return,
            "up" => self.focus_row(focused.saturating_sub(1), cx),
            "down" => self.focus_row(focused + 1, cx),
            "pageup" => self.focus_row(focused.saturating_sub(page.max(1)), cx),
            "pagedown" => self.focus_row(focused + page.max(1), cx),
            "home" => self.focus_row(0, cx),
            "end" => self.focus_row(usize::MAX, cx),
            "delete" => self.remove(focused, cx),
            "enter" => cx.emit(PageEvent::Go(self.rows[focused].subject.place())),
            _ => return,
        }
        cx.stop_propagation();
    }

    fn render_row(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        if index + LOAD_AHEAD > self.rows.len() && self.next.is_some() && self.load.is_none() && !self.has_failed {
            self.load(cx);
        }
        let theme = cx.global::<Theme>();
        let has_panel = page_width(window, cx) >= PANEL_FROM;
        if index == 0 {
            let Some(header) = &self.header else { return div().into_any_element() };
            let above = (!has_panel).then(|| {
                let (ink, color) = (header.ink(theme), header.background(theme, false));
                let card = div().p(px(MARGIN)).rounded(px(PANEL_RADIUS)).bg(color).text_color(ink.text);
                div().p(px(MARGIN)).child(card.child(self.render_header(header, false, &ink, window, cx)))
            });
            let (order, filters) = (self.render_order(header, theme, cx), self.render_filters(theme, cx));
            let hidden = self.render_hidden(theme, cx);
            let gap = match has_panel {
                true if order.is_none() && filters.is_none() && hidden.is_none() => MARGIN + DROP,
                true => MARGIN,
                false => 0.0,
            };
            let lines = [hidden, filters, order].into_iter().flatten();
            return div().pt(px(gap)).children(above).children(lines).into_any_element();
        }
        let row = self.place_row(has_panel);
        if index <= self.rows.len() {
            return row.child(self.render_video(index - 1, false, window, cx)).into_any_element();
        }
        let row = row.flex().justify_center().py_4();
        if self.has_failed {
            row.child(failure("More videos didn't load.", theme, cx, Self::load)).into_any_element()
        } else if self.next.is_some() || self.load.is_some() {
            row.child(spinner(theme)).into_any_element()
        } else if self.rows.is_empty() {
            row.child(notice("No videos in this playlist yet".into(), None, theme)).into_any_element()
        } else {
            row.into_any_element()
        }
    }

    fn place_row(&self, has_panel: bool) -> Div {
        let left = match (self.has_handles(), has_panel) {
            (true, _) => LEFT_WITH_HANDLES,
            (false, true) => LEFT,
            (false, false) => MARGIN,
        };
        div().w_full().pl(px(left)).pr(px(RIGHT))
    }

    fn render_order(&self, header: &Header, theme: &Theme, cx: &Context<Self>) -> Option<Div> {
        let mut orders = header.rights.orders.iter().enumerate();
        let chosen = orders.clone().find(|(index, order)| self.is_order(*index, order.is_selected));
        orders.next().filter(|_| !self.rows.is_empty())?;
        let label = chosen.map_or_else(|| "Sort".into(), |(_, order)| SharedString::from(order.name.clone()));
        let hover = theme.chip;
        let button = focusable("sort", theme)
            .h(px(36.0))
            .px_3()
            .flex()
            .items_center()
            .gap_2()
            .rounded_full()
            .hover(move |style| style.bg(hover))
            .text_size(px(14.0))
            .font_weight(FontWeight::MEDIUM)
            .child(Icon::Sort.view(24.0, theme.text))
            .child(label)
            .on_click(cx.listener(|this, event: &ClickEvent, window, cx| {
                this.open_order_menu(event.position(), window, cx);
            }));
        Some(div().flex().pl_3().pb_3().child(button))
    }

    fn render_placeholder(&self, window: &Window, cx: &Context<Self>) -> Div {
        let theme = cx.global::<Theme>();
        let has_panel = page_width(window, cx) >= PANEL_FROM;
        let height = f32::from(window.viewport_size().height);
        let panel = has_panel.then(|| {
            let card = div().size_full().p(px(MARGIN)).rounded(px(PANEL_RADIUS)).bg(theme.chip).overflow_hidden();
            let card = card.child(header::placeholder(true, theme));
            div().flex_none().w(px(PANEL + MARGIN)).h_full().pl(px(MARGIN)).py(px(MARGIN)).child(card)
        });
        let above = (!has_panel).then(|| {
            let card = div().p(px(MARGIN)).rounded(px(PANEL_RADIUS)).bg(theme.chip);
            div().p(px(MARGIN)).child(card.child(header::placeholder(false, theme)))
        });
        let rows = self.place_row(has_panel).child(row::placeholder(height, theme));
        let top = if has_panel { MARGIN + DROP } else { 0.0 };
        let list = div().flex_1().min_w_0().h_full().overflow_hidden().pt(px(top)).children(above).child(rows);
        div().relative().size_full().flex().children(panel).child(list)
    }

    fn render_panel(&self, header: &Header, theme: &Theme, window: &Window, cx: &Context<Self>) -> Div {
        let (panel, list) = (self.panel.clone(), self.list.clone());
        let ink = header.ink(theme);
        let card = div()
            .id("playlist-panel")
            .size_full()
            .p(px(MARGIN))
            .rounded(px(PANEL_RADIUS))
            .bg(header.background(theme, true))
            .text_color(ink.text)
            .overflow_y_scroll()
            .track_scroll(&self.panel)
            // On the website the page scrolls no matter where the mouse is.
            .on_scroll(cx.listener(move |_, event: &ScrollEvent, window, cx| {
                if panel.max_offset().y <= px(0.0) {
                    list.scroll_by_event(event, window, cx);
                }
            }))
            .child(self.render_header(header, true, &ink, window, cx));
        div().flex_none().w(px(PANEL + MARGIN)).h_full().pl(px(MARGIN)).py(px(MARGIN)).child(card)
    }

    // The row that the mouse holds, above all others.
    fn render_dragged(&self, window: &Window, cx: &Context<Self>) -> Option<Div> {
        let drag = self.drag.as_ref().filter(|drag| drag.has_moved)?;
        let top = px(drag.top()) - self.list.viewport_bounds().top();
        let row = self.render_video(drag.from, true, window, cx);
        let has_panel = page_width(window, cx) >= PANEL_FROM;
        Some(self.place_row(has_panel).absolute().left_0().right_0().top(top).child(row))
    }
}

impl Render for PlaylistPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.scroll_by_drag(window, cx);
        if self.moving_until.is_some_and(|until| Instant::now() < until) {
            window.request_animation_frame();
        }
        let theme = cx.global::<Theme>();
        let page = div().relative().size_full().flex();
        let Some(header) = &self.header else {
            let page = page.items_center().justify_center();
            return if self.is_missing {
                page.child(div().text_size(px(16.0)).child("This playlist doesn't exist, or it's private."))
            } else if self.has_failed {
                page.child(failure("This playlist didn't load.", theme, cx, Self::load))
            } else {
                self.render_placeholder(window, cx)
            };
        };
        let has_panel = page_width(window, cx) >= PANEL_FROM;
        let rows = cx.processor(Self::render_row);
        let watch = DragWatch {
            list: cx.weak_entity(),
            is_moving: self.drag.as_ref().is_some_and(|drag| drag.has_moved),
            is_pressed: self.is_pressed.clone(),
            drag_to: Self::drag_to,
            drop: Self::end_drag,
        };
        let has_save_menu = self.save.read(cx).look(cx).is_some();
        page.when(self.is_deleting(), |page| page.opacity(0.5))
            .when(has_panel, |page| page.child(self.render_panel(header, theme, window, cx)))
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .overflow_hidden()
                    .track_focus(&self.focus)
                    .on_key_down(cx.listener(Self::on_key))
                    .child(list(self.list.clone(), rows).size_full())
                    .children(self.render_dragged(window, cx)),
            )
            .children(page_scrollbar(&Scroller::List(self.list.clone()), cx))
            .child(watch.view())
            .child(self.menu.clone())
            .when(has_save_menu, |page| {
                let menu = anchored().position(self.save_position).snap_to_window_with_margin(px(8.0));
                page.child(deferred(menu.child(self.save.clone())).with_priority(2))
            })
            .child(self.form.clone())
            .child(self.share.clone())
            .child(self.add.clone())
            .child(self.confirm.clone())
    }
}

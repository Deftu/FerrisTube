mod drag;
mod header;
mod keys;
mod line;
mod row;
mod saved_menu;

use std::cell::Cell;
use std::collections::HashMap;
use std::mem::take;
use std::rc::Rc;
use std::sync::Arc;

use ferristube_downloads::{Item, VideoId};
use ferristube_ui::downloads::megabytes;
use gpui::prelude::*;
use gpui::{
    ClickEvent, Context, Div, Entity, EventEmitter, FocusHandle, Focusable, Pixels, Point, ScrollHandle, SharedString,
    Stateful, Subscription, Window, div, px,
};

use self::line::{DamagedText, Entry, HEADING, ItemText, Key, Line, Sort};
pub use self::saved_menu::{ask_to_remove, saved_menu};
use crate::autoscroll::Scroller;
use crate::buttons::plain;
use crate::cards::{notice, spinner};
use crate::confirm::Confirm;
use crate::downloads::DownloadList;
use crate::extensions::Extensions;
use crate::icons::Icon;
use crate::motion::{GLIDE_TIME, SLIDE, Transition};
use crate::navigation::{PageEvent, Place};
use crate::page_menu::{MenuEntry, PageMenu};
use crate::row_drag::{DragWatch, RowDrag};
use crate::scrollbar::page_scrollbar;
use crate::text_input::{Edited, TextInput};
use crate::theme::Theme;

const MARGIN: f32 = 24.0;
const WIDEST: f32 = 1096.0;
// Farther than a window is tall, a glide would only be a flicker.
const FAR: f32 = 1200.0;
const SPARE: f32 = 200.0;
const IN_PROGRESS: &str = "In progress";
const DAMAGED: &str = "Damaged";
const DOWNLOADED: &str = "Downloaded";

pub struct DownloadsPage {
    list: Entity<DownloadList>,
    search: Entity<TextInput>,
    // The search field can't be a tab stop itself.
    search_stop: FocusHandle,
    sort: Sort,
    lines: Vec<Line>,
    // The unfinished ones, which follow the first heading.
    active: usize,
    texts: HashMap<VideoId, Arc<ItemText>>,
    summary: SharedString,
    // The list of downloads has changed since the last frame.
    is_stale: bool,
    // The next change is too big to glide.
    jumps: bool,
    drag: Option<RowDrag>,
    is_pressed: Rc<Cell<bool>>,
    scroll: ScrollHandle,
    focus: FocusHandle,
    // The row that the keys are about.
    focused: Option<Key>,
    menu: Entity<PageMenu>,
    confirm: Entity<Confirm>,
    _subscriptions: [Subscription; 3],
}

impl EventEmitter<PageEvent> for DownloadsPage {}

impl DownloadsPage {
    pub fn new(cx: &mut Context<Self>) -> Self {
        let list = DownloadList::of(cx);
        let search = cx.new(|cx| TextInput::new("Search downloads", cx));
        let subscriptions = [
            cx.observe(&list, |this, _, cx| {
                this.is_stale = true;
                cx.notify();
            }),
            cx.subscribe(&search, |this, _, _: &Edited, cx| this.look_again(cx)),
            // One of them changes titles.
            cx.observe_global::<Extensions>(|this, cx| {
                this.texts.clear();
                this.is_stale = true;
                cx.notify();
            }),
        ];
        Self {
            list,
            search,
            search_stop: cx.focus_handle().tab_index(0).tab_stop(true),
            sort: Sort::Newest,
            lines: Vec::new(),
            active: 0,
            texts: HashMap::new(),
            summary: SharedString::default(),
            is_stale: true,
            jumps: true,
            drag: None,
            is_pressed: Rc::default(),
            scroll: ScrollHandle::new(),
            focus: cx.focus_handle().tab_index(0).tab_stop(true),
            focused: None,
            menu: cx.new(PageMenu::new),
            confirm: cx.new(Confirm::new),
            _subscriptions: subscriptions,
        }
    }

    pub fn scroller(&self) -> Scroller {
        Scroller::Page(self.scroll.clone())
    }

    // After another search or order, from the top.
    fn look_again(&mut self, cx: &mut Context<Self>) {
        self.is_stale = true;
        self.jumps = true;
        self.scroll.set_offset(Point::default());
        cx.notify();
    }

    fn clear_search(&mut self, cx: &mut Context<Self>) {
        self.search.update(cx, |input, cx| input.set_text("", cx));
        self.look_again(cx);
    }

    fn is_searching(&self, cx: &Context<Self>) -> bool {
        !self.search.read(cx).text().trim().is_empty()
    }

    fn follow(&mut self, cx: &Context<Self>) {
        let snapshot = self.list.read(cx).snapshot().clone();
        let mut known = take(&mut self.texts);
        let is_better = cx.global::<Extensions>().has_better_titles();
        let mut total = 0;
        let (mut active, mut finished) = (Vec::new(), Vec::new());
        let search = self.search.read(cx).text().to_lowercase();
        let words: Vec<_> = search.split_whitespace().collect();
        for item in &snapshot.items {
            total += item.saved;
            let old = known.remove(&item.id);
            let same = old.clone().filter(|text| Arc::ptr_eq(&text.item, item));
            let text = same.unwrap_or_else(|| Arc::new(ItemText::new(item.clone(), old.as_deref(), is_better)));
            self.texts.insert(item.id, text.clone());
            if text.has(&words) {
                if text.is_finished() { finished.push(text) } else { active.push(text) }
            }
        }
        self.sort.apply(&mut finished);
        self.summary = summary(snapshot.items.len(), total);

        let ids = |line: &Line| line.entry.key();
        let before: Vec<_> = self.lines.iter().skip(1).take(self.active).map(ids).collect();
        if !before.iter().copied().eq(active.iter().map(|text| Key::Video(text.item.id))) {
            self.cancel_drag();
        }
        self.active = active.len();
        let damaged = snapshot.damaged.iter().filter(|_| words.is_empty());
        let damaged: Vec<_> =
            damaged.map(|damaged| Entry::Damaged(Arc::new(DamagedText::new(damaged.clone())))).collect();
        let sections = [
            (IN_PROGRESS, active.into_iter().map(Entry::Item).collect()),
            (DAMAGED, damaged),
            (DOWNLOADED, finished.into_iter().map(Entry::Item).collect::<Vec<_>>()),
        ];
        let sections = sections.into_iter().filter(|(_, rows)| !rows.is_empty());
        let entries = sections.flat_map(|(name, rows)| [Entry::Heading(name)].into_iter().chain(rows));
        let mut places: HashMap<_, _> = self.lines.drain(..).map(|line| (line.entry.key(), line.top)).collect();
        // One that wasn't there appears in its place.
        let new = |entry: Entry| {
            let top = places.remove(&entry.key()).unwrap_or_else(|| Transition::at(f32::NAN));
            Line { entry, top }
        };
        self.lines = entries.map(new).collect();
        let is_still = take(&mut self.jumps) || cx.reduce_motion();
        self.arrange(is_still);
        if self.focused.is_none_or(|focused| self.line_of(focused).is_none()) {
            self.focused = self.lines.get(1).map(|line| line.entry.key());
        }
    }

    // Sends every row to its place, with a gap where the dragged one would land.
    fn arrange(&mut self, is_still: bool) {
        let drag = self.drag.as_ref().filter(|drag| drag.has_moved);
        let mut top = 0.0;
        for (index, line) in self.lines.iter_mut().enumerate() {
            let height = line.entry.height();
            let place = match (drag, index.checked_sub(1)) {
                (Some(drag), Some(row)) if row < self.active => {
                    if row == drag.from {
                        top += height;
                        continue;
                    }
                    HEADING + drag.place_of(row) as f32 * height
                }
                _ => top,
            };
            let now = line.top.value();
            if is_still || now.is_nan() || (now - place).abs() > FAR {
                line.top = Transition::at(place);
            } else {
                line.top.go(place, GLIDE_TIME, SLIDE);
            }
            top += height;
        }
    }

    fn height(&self) -> f32 {
        self.lines.iter().map(|line| line.entry.height()).sum()
    }

    fn line_of(&self, key: Key) -> Option<usize> {
        self.lines.iter().position(|line| line.entry.key() == key)
    }

    fn play(&self, id: VideoId, cx: &mut Context<Self>) {
        cx.emit(PageEvent::Go(Place::Saved(id.to_string())));
    }

    fn open_sort_menu(&mut self, position: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let entries = Sort::ALL.into_iter().map(|sort| {
            let this = cx.weak_entity();
            MenuEntry::choice(sort.name(), sort == self.sort, move |_, cx| {
                let _ = this.update(cx, |this, cx| {
                    this.sort = sort;
                    this.look_again(cx);
                });
            })
        });
        let entries = entries.collect();
        self.menu.update(cx, |menu, cx| menu.open(position, entries, window, cx));
    }

    // The menu of a finished download.
    fn open_menu(&mut self, item: &Arc<Item>, at: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let entries = saved_menu(item, &self.confirm, cx, |_, place, _, cx| cx.emit(PageEvent::Go(place)));
        self.menu.update(cx, |menu, cx| menu.open(at, entries, window, cx));
    }

    fn entry(
        &self,
        icon: Icon,
        label: &'static str,
        cx: &Context<Self>,
        act: impl Fn(&mut Self, &mut Window, &mut Context<Self>) + 'static,
    ) -> MenuEntry {
        let this = cx.weak_entity();
        MenuEntry::new(icon, label, move |window, cx| {
            let _ = this.update(cx, |this, cx| act(this, window, cx));
        })
    }

    fn render_lines(&self, window: &Window, cx: &Context<Self>) -> Stateful<Div> {
        let scrolled = -f32::from(self.scroll.offset().y);
        let visible = scrolled - SPARE..scrolled + f32::from(window.viewport_size().height) + SPARE;
        let dragged = self.drag.as_ref().filter(|drag| drag.has_moved).map(|drag| drag.from + 1);
        let lines = self.lines.iter().enumerate();
        let lines = lines.filter(|(index, line)| Some(*index) != dragged && visible.contains(&line.top.value()));
        let lines = lines.map(|(_, line)| self.render_line(&line.entry, line.top.value(), false, window, cx));
        let dragged = dragged.and_then(|index| self.lines.get(index)).zip(self.dragged_top());
        let dragged = dragged.map(|(line, top)| self.render_line(&line.entry, top, true, window, cx));
        let content = div()
            .relative()
            .w_full()
            .max_w(px(WIDEST))
            .mx_auto()
            .h(px(self.height() + MARGIN))
            .children(lines)
            .children(dragged);
        div()
            .id("downloads")
            .size_full()
            .overflow_y_scroll()
            .restrict_scroll_to_axis()
            .track_scroll(&self.scroll)
            .child(content)
    }

    fn render_empty(&self, theme: &Theme, cx: &Context<Self>) -> Div {
        let snapshot = self.list.read(cx).snapshot();
        let page = div().size_full().px(px(MARGIN)).py_16().flex().flex_col().items_center();
        match &snapshot.problem {
            Some(problem) => {
                let text = Some(problem.message.clone().into());
                page.child(notice("Your downloads can't be opened".into(), text, theme))
            }
            None if !snapshot.is_loaded => page.child(spinner(theme)),
            None if self.is_searching(cx) => page.child(notice("No downloads found".into(), None, theme)),
            None => {
                let text = "To save a video to your computer, choose Download below it or in its menu.";
                page.child(notice("No downloads yet".into(), Some(text.into()), theme))
            }
        }
    }
}

impl Render for DownloadsPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if take(&mut self.is_stale) {
            self.follow(cx);
        }
        self.scroll_by_drag(window);
        if self.lines.iter().any(|line| line.top.is_running()) {
            window.request_animation_frame();
        }
        if self.search_stop.is_focused(window) {
            cx.defer_in(window, |this, window, cx| window.focus(&this.search.focus_handle(cx), cx));
        }
        let theme = cx.global::<Theme>();
        let body = div().relative().flex_1().min_h_0().w_full();
        let body = if self.lines.is_empty() {
            body.child(self.render_empty(theme, cx))
        } else {
            body.track_focus(&self.focus)
                .on_key_down(cx.listener(Self::on_key))
                .child(self.render_lines(window, cx))
                .children(page_scrollbar(&self.scroller(), cx))
        };
        let watch = DragWatch {
            list: cx.weak_entity(),
            is_moving: self.drag.as_ref().is_some_and(|drag| drag.has_moved),
            is_pressed: self.is_pressed.clone(),
            drag_to: Self::drag_to,
            drop: Self::end_drag,
        };
        div()
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .text_size(px(14.0))
            .line_height(px(20.0))
            .child(self.render_header(theme, window, cx))
            .child(body)
            .child(watch.view())
            .child(self.menu.clone())
            .child(self.confirm.clone())
    }
}

// For pages that didn't load.
pub fn go_button<T: EventEmitter<PageEvent>>(theme: &Theme, cx: &Context<T>) -> Stateful<Div> {
    plain("go-to-downloads", theme)
        .text_color(theme.link)
        .child("Go to downloads")
        .on_click(cx.listener(|_, _: &ClickEvent, _, cx| cx.emit(PageEvent::Go(Place::Downloads))))
}

fn summary(count: usize, total: u64) -> SharedString {
    match count {
        0 => SharedString::default(),
        1 => format!("1 video • {}", megabytes(total)).into(),
        count => format!("{count} videos • {}", megabytes(total)).into(),
    }
}

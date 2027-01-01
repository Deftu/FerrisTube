mod deed;
mod keys;
mod row;

use std::cmp::Reverse;
use std::collections::HashMap;
use std::mem::take;
use std::sync::Arc;
use std::time::{Duration, Instant};

use ferristube_backend::downloads::can_resume;
use ferristube_downloads::VideoId;
use ferristube_streamer::Cover;
use ferristube_ui::downloads::{Kind, RowText, finished_at, megabytes};
use gpui::prelude::*;
use gpui::{
    AnyElement, App, ClickEvent, Context, Div, Empty, Entity, EventEmitter, FocusHandle, Pixels, Point, ScrollHandle,
    SharedString, Subscription, Task, Window, div, point, px,
};

use self::deed::{Deed, Stop};
use crate::autoscroll::Scroller;
use crate::buttons::plain;
use crate::cards::spinner;
use crate::confirm::Confirm;
use crate::downloads::{DownloadList, Total};
use crate::downloads_page::saved_menu;
use crate::extensions::Extensions;
use crate::motion::{GLIDE_TIME, Presence, SLIDE, Transition};
use crate::navigation::{PageEvent, Place};
use crate::page_menu::PageMenu;
use crate::popover::{Origin, card, popover};
use crate::scrollbar::scrollbar;
use crate::streamer::{Streamer, covers, small_cover};
use crate::theme::Theme;
use crate::top_bar::downloads_right;
use crate::watch_page::TOP_BAR;

const WIDTH: f32 = 480.0;
const TOP: f32 = TOP_BAR - 4.0;
const MARGIN: f32 = 8.0;
const TITLE: f32 = 48.0;
const FOOTER: f32 = 48.0;
const MAX_HEIGHT: f32 = 592.0;
const MESSAGE_HEIGHT: f32 = 160.0;
const ROW: f32 = 80.0;
const BUTTON: f32 = 36.0;
// The page has all of them.
const FINISHED: usize = 5;
// The drive is never asked more often than this.
const FREE_PAUSE: Duration = Duration::from_secs(3);

// The list below the button in the top bar.
pub struct DownloadsPanel {
    list: Entity<DownloadList>,
    presence: Presence,
    // The person wants to see the list though Streamer mode covers it.
    is_uncovered: bool,
    rows: Vec<Row>,
    // Of all rows together.
    height: Transition,
    // What the button at the top does.
    all: Option<All>,
    // The downloads have changed since the last frame.
    is_stale: bool,
    // The next change shows without a glide.
    jumps: bool,
    free: Option<SharedString>,
    free_load: Option<Task<()>>,
    free_asked: Option<Instant>,
    cursor: Option<Stop>,
    scroll: ScrollHandle,
    menu: Entity<PageMenu>,
    confirm: Entity<Confirm>,
    focus: FocusHandle,
    // What had the focus before.
    back: Option<FocusHandle>,
    _subscriptions: [Subscription; 3],
}

struct Row {
    text: Arc<RowText>,
    // From the top of the list, in pixels.
    top: Transition,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum All {
    Pause,
    Resume,
}

impl EventEmitter<PageEvent> for DownloadsPanel {}

impl DownloadsPanel {
    pub fn new(cx: &mut Context<Self>) -> Self {
        let list = DownloadList::of(cx);
        let subscriptions = [
            cx.observe(&list, |this, _, cx| {
                this.is_stale = true;
                if this.presence.is_there() {
                    this.read_free_space(cx);
                    cx.notify();
                }
            }),
            cx.observe(&Total::of(cx), |this, total, cx| {
                if this.presence.is_shown() {
                    total.update(cx, Total::see);
                }
            }),
            cx.observe_global::<Streamer>(|this, cx| {
                this.is_uncovered = false;
                this.menu.update(cx, PageMenu::drop_entries);
                this.confirm.update(cx, Confirm::drop_question);
                cx.notify();
            }),
        ];
        Self {
            list,
            presence: Presence::hidden(),
            is_uncovered: false,
            rows: Vec::new(),
            height: Transition::at(0.0),
            all: None,
            is_stale: true,
            jumps: true,
            free: None,
            free_load: None,
            free_asked: None,
            cursor: None,
            scroll: ScrollHandle::new(),
            menu: cx.new(PageMenu::new),
            confirm: cx.new(Confirm::new),
            focus: cx.focus_handle(),
            back: None,
            _subscriptions: subscriptions,
        }
    }

    pub fn is_open(&self) -> bool {
        self.presence.is_shown()
    }

    pub fn toggle(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.presence.is_shown() {
            return self.close(window, cx);
        }
        self.presence.set(true);
        self.is_uncovered = false;
        self.back = window.focused(cx);
        window.focus(&self.focus, cx);
        self.scroll.set_offset(Point::default());
        self.jumps = true;
        self.follow(cx);
        self.cursor = window.last_input_was_keyboard().then(|| self.stops(cx).first().copied()).flatten();
        self.free_asked = None;
        self.read_free_space(cx);
        Total::of(cx).update(cx, Total::see);
        cx.notify();
    }

    // Returns false for a download that only the page has.
    pub fn show(&mut self, id: VideoId, window: &mut Window, cx: &mut Context<Self>) -> bool {
        self.follow(cx);
        if self.row_of(id).is_none() {
            return false;
        }
        if !self.presence.is_shown() {
            self.toggle(window, cx);
        }
        self.reveal(id);
        true
    }

    fn close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.presence.set(false);
        if let Some(back) = self.back.take() {
            window.focus(&back, cx);
        }
        cx.notify();
    }

    fn go(&mut self, place: Place, window: &mut Window, cx: &mut Context<Self>) {
        self.close(window, cx);
        cx.emit(PageEvent::Go(place));
    }

    fn read_free_space(&mut self, cx: &mut Context<Self>) {
        if self.free_asked.is_some_and(|asked| asked.elapsed() < FREE_PAUSE) {
            return;
        }
        self.free_asked = Some(Instant::now());
        let free = self.list.read(cx).free_space(cx);
        self.free_load = Some(cx.spawn(async move |this, cx| {
            let free = free.await.map(|free| SharedString::from(format!("{} free", megabytes(free))));
            let _ = this.update(cx, |this, cx| {
                if this.free != free {
                    this.free = free;
                    cx.notify();
                }
            });
        }));
    }

    fn follow(&mut self, cx: &Context<Self>) {
        self.is_stale = false;
        let snapshot = self.list.read(cx).snapshot().clone();
        let (mut finished, mut open): (Vec<_>, Vec<_>) =
            snapshot.items.iter().partition(|item| Kind::of(item) == Kind::Finished);
        finished.sort_unstable_by_key(|item| Reverse(finished_at(item)));
        finished.truncate(FINISHED);
        open.sort_by_key(|item| Kind::of(item));
        let active = open.iter().filter(|item| matches!(Kind::of(item), Kind::Running | Kind::Waiting)).count();
        let stopped = open.iter().filter(|item| can_resume(item)).count();
        self.all = match active {
            _ if active + stopped < 2 => None,
            0 => Some(All::Resume),
            _ => Some(All::Pause),
        };

        let is_still = take(&mut self.jumps) || cx.reduce_motion();
        let cursor_row = self.cursor_row();
        let mut known: HashMap<_, _> = self.rows.drain(..).map(|row| (row.text.item.id, row)).collect();
        let is_better = cx.global::<Extensions>().has_better_titles();
        let mut waiting = 0;
        for (index, item) in open.into_iter().chain(finished).enumerate() {
            let place = waiting;
            waiting += usize::from(Kind::of(item) == Kind::Waiting);
            let top = index as f32 * ROW;
            let old = known.remove(&item.id);
            let text = old.as_ref().map(|row| &row.text);
            let text = text
                .filter(|text| Arc::ptr_eq(&text.item, item) && (text.kind != Kind::Waiting || text.place == place));
            let text = text.cloned().unwrap_or_else(|| Arc::new(RowText::new(item.clone(), place, is_better)));
            let mut glide = old.filter(|_| !is_still).map_or_else(|| Transition::at(top), |row| row.top);
            glide.go(top, GLIDE_TIME, SLIDE);
            self.rows.push(Row { text, top: glide });
        }
        let height = self.rows.len() as f32 * ROW;
        if is_still {
            self.height = Transition::at(height);
        } else {
            self.height.go(height, GLIDE_TIME, SLIDE);
        }
        self.mend_cursor(cursor_row, cx);
    }

    fn row_of(&self, id: VideoId) -> Option<usize> {
        self.rows.iter().position(|row| row.text.item.id == id)
    }

    fn reveal(&self, id: VideoId) {
        let Some(top) = self.row_of(id).map(|row| row as f32 * ROW) else { return };
        let view = f32::from(self.scroll.bounds().size.height);
        let scrolled = -f32::from(self.scroll.offset().y);
        // Before its first frame, the list doesn't know how high it is.
        let lowest = if view > 0.0 { top + ROW - view } else { top - ROW };
        self.scroll.set_offset(point(px(0.0), px(-scrolled.min(top).max(lowest).max(0.0))));
    }

    fn act(&mut self, stop: Stop, at: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let (id, deed) = match stop {
            Stop::ShowAll => return self.go(Place::Downloads, window, cx),
            Stop::All => {
                let all = self.all;
                return self.list.update(cx, |list, cx| match all {
                    Some(All::Pause) => list.pause_all(cx),
                    Some(All::Resume) => list.resume_all(cx),
                    None => {}
                });
            }
            Stop::Row(id, deed) => (id, deed),
        };
        match deed {
            Deed::Play => self.go(Place::Saved(id.to_string()), window, cx),
            Deed::Pause => self.list.update(cx, |list, cx| list.pause(id, cx)),
            Deed::Resume | Deed::TryAgain | Deed::Agree => self.list.update(cx, |list, cx| list.resume(id, cx)),
            Deed::Cancel => self.list.update(cx, |list, cx| list.cancel(id, cx)),
            Deed::StopSaving => {
                if let Some(export) = self.list.read(cx).export_of(id) {
                    export.cancel();
                }
            }
            Deed::More => {
                let Some(row) = self.row_of(id).and_then(|row| self.rows.get(row)) else { return };
                let entries = saved_menu(&row.text.item, &self.confirm, cx, Self::go);
                self.menu.update(cx, |menu, cx| menu.open(at, entries, window, cx));
            }
        }
    }

    fn render_title(&self, theme: &Theme, window: &Window, cx: &Context<Self>) -> Div {
        let all = self.all.map(|all| {
            plain("all-downloads", theme)
                .tab_stop(false)
                .h(px(BUTTON))
                .when(self.is_at(Stop::All, window), |button| button.border_color(theme.text))
                .child(if all == All::Pause { "Pause all" } else { "Resume all" })
                .on_click(cx.listener(|this, _, window, cx| this.act(Stop::All, Point::default(), window, cx)))
        });
        div()
            .h(px(TITLE))
            .pl_4()
            .pr_2()
            .flex()
            .items_center()
            .justify_between()
            .border_b_1()
            .border_color(theme.outline)
            .text_size(px(16.0))
            .child("Downloads")
            .children(all)
    }

    fn render_footer(&self, theme: &Theme, window: &Window, cx: &Context<Self>) -> Div {
        let show_all = plain("show-downloads", theme)
            .tab_stop(false)
            .h(px(BUTTON))
            .text_color(theme.link)
            .when(self.is_at(Stop::ShowAll, window), |button| button.border_color(theme.text))
            .child("Show all")
            .on_click(cx.listener(|this, _, window, cx| this.act(Stop::ShowAll, Point::default(), window, cx)));
        div()
            .h(px(FOOTER))
            .pl_2()
            .pr_4()
            .flex()
            .items_center()
            .justify_between()
            .border_t_1()
            .border_color(theme.outline)
            .child(show_all)
            .children(self.free.clone().map(|free| {
                div().text_size(px(12.0)).line_height(px(18.0)).text_color(theme.text_secondary).child(free)
            }))
    }

    pub(super) fn is_covered(&self, cx: &App) -> bool {
        !self.is_uncovered && covers(Cover::Pages, cx)
    }

    pub(super) fn uncover(&mut self, cx: &mut Context<Self>) {
        self.is_uncovered = true;
        cx.notify();
    }

    fn render_content(&self, max_height: f32, theme: &Theme, window: &Window, cx: &Context<Self>) -> AnyElement {
        if self.is_covered(cx) {
            let text = "Streamer mode is on, so your downloads are covered.";
            let on_show = cx.listener(|this, _: &ClickEvent, _, cx| this.uncover(cx));
            return small_cover("show-downloads-list", text, theme, on_show).into_any_element();
        }
        if self.rows.is_empty() {
            return self.render_empty(theme, cx).into_any_element();
        }
        let height = self.height.value().min(max_height);
        let scrolled = -f32::from(self.scroll.offset().y);
        let visible = scrolled - ROW..scrolled + height;
        let rows = self.rows.iter().filter(|row| visible.contains(&row.top.value()));
        let rows = rows.map(|row| self.render_row(row, theme, window, cx));
        let list = div()
            .id("downloads")
            .size_full()
            .overflow_y_scroll()
            .restrict_scroll_to_axis()
            .track_scroll(&self.scroll)
            .child(div().relative().w_full().h(px(self.height.value())).children(rows));
        div()
            .relative()
            .w_full()
            .h(px(height))
            .child(list)
            .child(scrollbar(&Scroller::Page(self.scroll.clone())))
            .into_any_element()
    }

    fn render_empty(&self, theme: &Theme, cx: &Context<Self>) -> Div {
        let snapshot = self.list.read(cx).snapshot();
        let middle = div()
            .w_full()
            .h(px(MESSAGE_HEIGHT))
            .px_8()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap_1()
            .text_center();
        let (title, text): (_, SharedString) = match &snapshot.problem {
            Some(problem) => ("Your downloads can't be opened", problem.message.clone().into()),
            None if !snapshot.is_loaded => return middle.child(spinner(theme)),
            None => ("Nothing downloaded yet", "Choose Download below a video or in its menu.".into()),
        };
        middle.child(title).child(div().text_color(theme.text_secondary).child(text))
    }
}

impl Render for DownloadsPanel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(look) = self.presence.look(cx) else { return Empty.into_any_element() };
        if self.is_stale {
            self.follow(cx);
        }
        if self.height.is_running() || self.rows.iter().any(|row| row.top.is_running()) {
            window.request_animation_frame();
        }
        let theme = cx.global::<Theme>();
        let view = window.viewport_size();
        let max_height = (f32::from(view.height) - TOP - TITLE - FOOTER - 2.0 * MARGIN).min(MAX_HEIGHT);
        let content = div()
            .occlude()
            .border_1()
            .rounded(px(12.0))
            .overflow_hidden()
            .text_size(px(14.0))
            .line_height(px(20.0))
            .text_color(theme.text)
            // Before a button takes the focus from the panel, whose keys go on working after a click.
            .capture_any_mouse_down(|_, window, _| window.prevent_default())
            .on_any_mouse_down(|_, _, cx| cx.stop_propagation())
            .child(self.render_title(theme, window, cx))
            .child(self.render_content(max_height, theme, window, cx))
            .child(self.render_footer(theme, window, cx));
        let right = downloads_right(window, cx);
        let panel = div()
            .absolute()
            .top(px(TOP))
            .right(px(right))
            .w(px(WIDTH).min(view.width - px(right + MARGIN)))
            .child(popover(look, Origin::TOP_RIGHT, card(theme), content));
        // Around the panel, so that a click which closes it doesn't also press what is behind.
        div()
            .absolute()
            .top_0()
            .left_0()
            .w(view.width)
            .h(view.height)
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::on_key))
            .when(!look.is_leaving, |around| {
                around.occlude().on_any_mouse_down(cx.listener(|this, _, window, cx| {
                    cx.stop_propagation();
                    window.prevent_default();
                    this.close(window, cx);
                }))
            })
            .child(panel)
            .child(self.menu.clone())
            .child(self.confirm.clone())
            .into_any_element()
    }
}

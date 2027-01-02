use std::cmp::Reverse;
use std::collections::HashMap;
use std::mem::{replace, take};
use std::sync::Arc;

use ferristube_backend::{KnownWords, LeftOff, Word, word};
use ferristube_downloads::{Item, ProblemKind, Snapshot, State};
use ferristube_text as text;
use ferristube_ui::downloads::{Kind, finished_at, megabytes};
use ferristube_ui::icons::Icon;
use ferristube_ui::theme::Theme;
use gpui::prelude::*;
use gpui::{
    AnyElement, Context, Div, Entity, EventEmitter, FontWeight, Pixels, Role, SharedString, Stateful, Subscription,
    Task, UniformListScrollHandle, Window, div, px, uniform_list,
};

use super::DownloadList;
use super::row::Row;
use crate::destination::PageEvent;
use crate::letters::{Grows, grown_row};
use crate::press::Touchable;
use crate::settings::Settings;
use crate::soon::message;
use crate::tabs::bar_height;
use crate::tools::Tools;
use crate::top_bar::{icon_button, title_bar};
use crate::video_row::{ASPECT, thumbnail};
use crate::wide::{ROWS, margin, page_insets};

const PICTURE: f32 = 160.0;
const SIDE: f32 = 12.0;
const ABOVE: f32 = 6.0;
const BUTTON: f32 = 40.0;
const ROW: f32 = PICTURE / ASPECT + 2.0 * ABOVE;
const FACTS: f32 = 32.0;
// The small player mustn't cover the last video for good.
const LAST_SPACE: f32 = 140.0;

// Everything that is downloaded, or on its way.
pub struct DownloadsPage {
    list: Entity<DownloadList>,
    // What the rows are made of.
    snapshot: Arc<Snapshot>,
    rows: Vec<Row>,
    left_off: LeftOff,
    // How much all of it takes up, and what is still free.
    size: u64,
    free: Option<u64>,
    sizes: SharedString,
    measured: usize,
    measure: Option<Task<()>>,
    scroll: UniformListScrollHandle,
    _list: Subscription,
    _tools: Subscription,
    _words: Subscription,
}

impl EventEmitter<PageEvent> for DownloadsPage {}

impl DownloadsPage {
    pub fn new(cx: &mut Context<Self>) -> Self {
        let list = DownloadList::of(cx);
        let left_off = LeftOff::beside(&Settings::file(cx), cx);
        let mut this = Self {
            _list: cx.observe(&list, |this, _, cx| this.follow(cx)),
            _tools: cx.observe_global::<Tools>(Self::look_again),
            _words: cx.observe_global::<KnownWords>(|this, cx| {
                this.write_sizes();
                this.look_again(cx);
            }),
            list,
            snapshot: Arc::default(),
            rows: Vec::new(),
            left_off,
            size: 0,
            free: None,
            sizes: SharedString::default(),
            measured: usize::MAX,
            measure: None,
            scroll: UniformListScrollHandle::new(),
        };
        this.follow(cx);
        this
    }

    // Something was watched meanwhile.
    pub fn look_again(&mut self, cx: &mut Context<Self>) {
        self.rows.clear();
        self.follow(cx);
    }

    fn follow(&mut self, cx: &mut Context<Self>) {
        let list = self.list.read(cx);
        let snapshot = list.known().snapshot().clone();
        let before = replace(&mut self.snapshot, snapshot.clone());
        if self.renew(&before, cx) {
            return;
        }
        let mut old: HashMap<_, _> = take(&mut self.rows).into_iter().map(|row| (row.id, row)).collect();
        let is_better = cx.global::<Tools>().has_better_titles();
        let mut waiting = 0;
        let mut row = |item: &Arc<Item>| {
            let place = waiting;
            if item.state == State::Waiting {
                waiting += 1;
            }
            let known = old.remove(&item.id).filter(|row| row.is_same(item, place));
            known.unwrap_or_else(|| Row::new(item.clone(), place, is_better, &self.left_off))
        };
        let mut rows: Vec<_> = snapshot.items.iter().map(&mut row).collect();
        let kind = |row: &Row| row.text.as_ref().map_or(Kind::Failed, |text| text.kind);
        rows.extend(snapshot.damaged.iter().map(Row::damaged));
        // Those that go on keep their order, and the newest of the others comes first.
        rows.sort_by_key(|row| (kind(row), Reverse(row.text.as_ref().and_then(|text| finished_at(&text.item)))));
        self.rows = rows;
        self.size = snapshot.items.iter().map(|item| item.saved).sum();
        self.write_sizes();
        let finished = snapshot.items.iter().filter(|item| matches!(item.state, State::Finished(_))).count();
        if self.measured != finished {
            self.measured = finished;
            let free = self.list.read(cx).free_space(cx);
            self.measure = Some(cx.spawn(async move |this, cx| {
                let free = free.await;
                let _ = this.update(cx, |this, cx| {
                    this.free = free;
                    this.write_sizes();
                    cx.notify();
                });
            }));
        }
        cx.notify();
    }

    // While one of them loads, only its own row changes, several times a second. Returns false if there's more to do.
    fn renew(&mut self, before: &Snapshot, cx: &mut Context<Self>) -> bool {
        let now = self.snapshot.clone();
        let is_as_far = |old: &State, new: &State| {
            old == new || matches!((old, new), (State::Downloading { .. }, State::Downloading { .. }))
        };
        let is_place = |(old, new): (&Arc<Item>, &Arc<Item>)| old.id == new.id && is_as_far(&old.state, &new.state);
        let is_same = !self.rows.is_empty()
            && before.items.len() == now.items.len()
            && Arc::ptr_eq(&before.damaged, &now.damaged)
            && before.items.iter().zip(&now.items).all(is_place);
        if !is_same {
            return false;
        }
        let is_better = cx.global::<Tools>().has_better_titles();
        let changed = before.items.iter().zip(&now.items).filter(|(old, new)| !Arc::ptr_eq(old, new));
        let mut has_changed = false;
        for (_, item) in changed {
            let Some(row) = self.rows.iter_mut().find(|row| row.id == item.id) else { return false };
            let Some((place, kind)) = row.text.as_ref().map(|text| (text.place, text.kind)) else { return false };
            *row = Row::new(item.clone(), place, is_better, &self.left_off);
            // Another kind has another place in the list.
            if row.text.as_ref().is_none_or(|text| text.kind != kind) {
                return false;
            }
            has_changed = true;
        }
        if has_changed {
            self.size = now.items.iter().map(|item| item.saved).sum();
            self.write_sizes();
        }
        // What is saved as a file has its progress in the list itself.
        cx.notify();
        true
    }

    fn write_sizes(&mut self) {
        let size = megabytes(self.size);
        self.sizes = match self.free {
            Some(free) => {
                let values = text::phone_downloads::SizesValues { size: &size, free: &megabytes(free) };
                text::phone_downloads::sizes(values).into()
            }
            None => size.into(),
        };
    }

    fn open(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(row) = self.rows.get(index) else { return };
        let (id, video) = (row.id, row.video.clone());
        match row.text.as_ref().map(|text| text.kind) {
            Some(Kind::Finished) => cx.emit(PageEvent::Open(video)),
            Some(_) => self.list.update(cx, |list, cx| list.open_options(&video, false, cx)),
            None => self.list.update(cx, |list, cx| list.open_damaged(id, cx)),
        }
    }

    fn render_row(&self, index: usize, theme: &Theme, cx: &Context<Self>) -> Option<Stateful<Div>> {
        let row = self.rows.get(index)?;
        let kind = row.text.as_ref().map(|text| text.kind);
        let list = self.list.read(cx);
        let facts = match (&row.text, list.export_of(row.id)) {
            (_, Some(export)) => export.text.clone(),
            (Some(text), None) if text.kind == Kind::Waiting => {
                list.waits_for().map_or_else(|| text.facts.clone(), |reason| reason.get().into())
            }
            // The rest of the sentence wouldn't fit.
            (Some(text), None) if is_full(&text.item) => text::phone_downloads::NO_SPACE.get().into(),
            (Some(text), None) => text.facts.clone(),
            (None, None) => SharedString::default(),
        };
        let (icon, label) = match kind {
            Some(Kind::Running | Kind::Waiting) => (Icon::Pause, text::downloads::PAUSE),
            Some(Kind::Paused) => (Icon::Play, text::downloads::RESUME),
            Some(Kind::Failed) => (Icon::Replay, text::common::TRY_AGAIN),
            _ => (Icon::More, text::common::MORE),
        };
        let id = row.id;
        let act = cx.listener(move |this, _, _, cx| {
            cx.stop_propagation();
            let Some(video) = this.rows.get(index).filter(|row| row.id == id).map(|row| row.video.clone()) else {
                return;
            };
            this.list.update(cx, |list, cx| match kind {
                Some(Kind::Running | Kind::Waiting) => list.pause(id, cx),
                Some(Kind::Paused | Kind::Failed) => list.resume(id, cx),
                Some(_) => list.open_options(&video, false, cx),
                None => list.open_damaged(id, cx),
            });
        });
        let button = div()
            .id("act")
            .role(Role::Button)
            .aria_label(label.get())
            .flex_none()
            .size(px(BUTTON))
            .flex()
            .items_center()
            .justify_center()
            .rounded_full()
            .lights_up(theme)
            .on_click(act)
            .child(icon.view(if kind == Some(Kind::Finished) { 20.0 } else { 24.0 }, theme.text));
        let title = div().text_size(px(14.0)).line_height(px(20.0)).font_weight(FontWeight::MEDIUM);
        let line = div().mt(px(2.0)).tall(FACTS).text_size(px(12.0)).line_height(px(16.0));
        let words = div()
            .flex_1()
            .min_w_0()
            .child(title.line_clamp(2).text_ellipsis().child(row.video.title.clone()))
            .child(line.text_color(theme.text_secondary).line_clamp(2).text_ellipsis().child(facts));
        Some(
            div()
                .id(("download", index))
                .role(Role::Button)
                .aria_label(row.video.title.clone())
                .w_full()
                .h(px(grown_row(ROW, 2.0 * ABOVE + 2.0, &[(14.0, 20.0), (14.0, 20.0), (12.0, 16.0), (12.0, 16.0)])))
                .pl(px(SIDE))
                .py(px(ABOVE))
                .flex()
                .gap(px(SIDE))
                .ripples(theme)
                .on_click(cx.listener(move |this, _, _, cx| this.open(index, cx)))
                .child(thumbnail(&row.video, row.video.thumbnail.clone(), PICTURE, PICTURE / ASPECT, 8.0, theme))
                .child(words)
                .child(button),
        )
    }

    fn render_list(&self, bar: Pixels, side: Pixels, theme: &Theme, cx: &Context<Self>) -> AnyElement {
        if self.rows.is_empty() {
            return match self.list.read(cx).known().snapshot().is_loaded {
                true => message(Some(Icon::Download), text::downloads::NONE.get().into(), None, theme)
                    .pb(bar)
                    .into_any_element(),
                false => div().into_any_element(),
            };
        }
        let rows = cx.processor(|this, range: std::ops::Range<usize>, _, cx| {
            let theme = cx.global::<Theme>().clone();
            range.filter_map(|index| this.render_row(index, &theme, cx)).collect::<Vec<_>>()
        });
        div()
            .size_full()
            .flex()
            .flex_col()
            .child(
                div()
                    .flex_none()
                    .px(px(SIDE) + side)
                    .pb_2()
                    .text_size(px(13.0))
                    .text_color(theme.text_secondary)
                    .child(self.sizes.clone()),
            )
            .child(
                uniform_list("downloads", self.rows.len(), rows)
                    .track_scroll(&self.scroll)
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .px(side)
                    .pb(px(LAST_SPACE) + bar),
            )
            .into_any_element()
    }
}

fn is_full(item: &Item) -> bool {
    matches!(&item.state, State::Paused(Some(problem)) if problem.kind == ProblemKind::DiskFull)
}

impl Render for DownloadsPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let safe = page_insets(window);
        let theme = cx.global::<Theme>().clone();
        let (leaver, list) = (cx.weak_entity(), self.list.clone());
        let bar = title_bar(text::downloads::TITLE.get().into(), &theme, move |_, cx| {
            let _ = leaver.update(cx, |_, cx| cx.emit(PageEvent::Leave));
        });
        let gear = icon_button("download-settings", Icon::SettingsOutline, word(Word::Settings, cx), 24.0, &theme)
            .on_click(move |_, _, cx| list.update(cx, |list, cx| list.open_settings(cx)));
        div()
            .size_full()
            .pt(safe.top)
            .pl(safe.left)
            .pr(safe.right)
            .flex()
            .flex_col()
            .bg(theme.background)
            .child(bar.pr_0().child(gear))
            .child(div().flex_1().min_h_0().w_full().child(self.render_list(
                bar_height(window),
                margin(ROWS, window),
                &theme,
                cx,
            )))
    }
}

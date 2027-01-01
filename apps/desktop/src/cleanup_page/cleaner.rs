use std::collections::HashSet;
use std::ops::Range;

use ferristube_account::Identity;
use ferristube_backend::{Word, word};
use gpui::prelude::*;
use gpui::{
    AnyElement, App, ClickEvent, Context, Div, Entity, EventEmitter, FocusHandle, Focusable, FontWeight, Hsla,
    MouseButton, MouseDownEvent, Role, SharedString, Stateful, Subscription, Task, Toggled, Window, div, px, rgba,
    uniform_list,
};
use log::Level;

use super::bar::Bar;
use super::keys::{
    Choose, Dismiss, Down, ExtendDown, ExtendPageDown, ExtendPageUp, ExtendToFirst, ExtendToLast, ExtendUp, FILTER,
    First, GoToList, LIST, Last, MenuDown, MenuUp, NextControl, Open, PAGE, PageDown, PageUp, PreviousControl, Remove,
    SelectAll, Toggle, Up,
};
use super::kind::{Found, Kind};
use super::list_name::ListName;
use super::menu::Menu;
use super::question::Question;
use super::receipt::Receipt;
use super::table::Table;
use super::work::{Report, Work};
use crate::autoscroll::Scroller;
use crate::backend::{Backend, unless_offline};
use crate::cards::{failure, notice, spinner};
use crate::extensions::Extensions;
use crate::feed_view::list_width;
use crate::form::focusable;
use crate::icons::Icon;
use crate::navigation::PageEvent;
use crate::scrollbar::page_scrollbar;
use crate::text_input::{Edited, TextInput};
use crate::theme::Theme;
use crate::tooltip::tooltip;

const PAGE_ROWS: isize = 8;
const CHECKBOX: f32 = 44.0;
// Far more than YouTube allows in a list. Keeps a damaged answer from loading forever.
const MAX_ROWS: usize = 20_000;

pub struct Cleaner<K: Kind> {
    pub backend: Backend,
    pub kind: K,
    pub table: Table<K::Row>,
    pub(super) who: Option<Identity>,
    load: Load,
    next: Option<String>,
    // Something was changed since the list was loaded, so the next page would begin in the wrong place.
    pub(super) is_shifted: bool,
    input: Entity<TextInput>,
    // The input itself can't be reached with Tab, so this stands in for it.
    input_stop: FocusHandle,
    summary: SharedString,
    selection: SharedString,
    pub(super) receipts: Vec<Receipt>,
    // About the change that "Undo" takes back. Empty if there is none.
    pub(super) undo_text: SharedString,
    pub(super) receipts_load: Option<Task<()>>,
    pub(super) work: Option<Work>,
    pub(super) report: Option<Report>,
    pub(super) bar: Bar,
    pub(super) menu: Option<Menu<K>>,
    pub(super) question: Option<Question>,
    focus: FocusHandle,
    pub(super) list_focus: FocusHandle,
    // Only there while the page is on screen.
    screen: Option<Subscription>,
    _subscriptions: [Subscription; 2],
}

enum Load {
    Waiting,
    Running(#[expect(dead_code, reason = "dropping it stops the loading")] Task<()>),
    Failed,
    Done,
}

struct OnScreen;

impl<K: Kind> EventEmitter<PageEvent> for Cleaner<K> {}

impl<K: Kind> Cleaner<K> {
    pub fn new(cx: &mut Context<Self>) -> Self {
        let input = cx.new(|cx| TextInput::new(K::FILTER_HINT, cx));
        let subscriptions = [
            cx.subscribe(&input, |this, _, _: &Edited, cx| {
                this.arrange(cx);
                this.table.go_to_top();
            }),
            Extensions::redraw_with_brandings(cx),
        ];
        Self {
            backend: cx.global::<Backend>().clone(),
            kind: K::new(),
            table: Table::new(),
            who: None,
            load: Load::Waiting,
            next: None,
            is_shifted: false,
            input,
            input_stop: cx.focus_handle().tab_index(0).tab_stop(true),
            summary: SharedString::default(),
            selection: SharedString::default(),
            receipts: Vec::new(),
            undo_text: SharedString::default(),
            receipts_load: None,
            work: None,
            report: None,
            bar: Bar::new(),
            menu: None,
            question: None,
            focus: cx.focus_handle(),
            list_focus: cx.focus_handle().tab_index(0).tab_stop(true),
            screen: None,
            _subscriptions: subscriptions,
        }
    }

    // Keeps what is already there if it's opened again.
    pub fn open(&mut self, cx: &mut Context<Self>) {
        match self.load {
            Load::Waiting => {
                self.load_receipts(cx);
                self.reload(cx);
            }
            Load::Failed => self.load_again(cx),
            Load::Running(_) | Load::Done => {}
        }
    }

    // For when someone else is signed in, or nobody. A change that is running stops here; what it did so
    // far is on disk.
    pub fn forget(&mut self, cx: &mut Context<Self>) {
        self.load = Load::Waiting;
        self.next = None;
        self.who = None;
        self.table = Table::new();
        self.receipts.clear();
        self.undo_text = SharedString::default();
        self.receipts_load = None;
        self.work = None;
        self.report = None;
        self.menu = None;
        self.question = None;
        self.kind.forget(cx);
        self.summarize();
        cx.notify();
    }

    pub fn scroller(&self) -> Scroller {
        Scroller::Page(self.table.scroll.0.borrow().base_handle.clone())
    }

    pub fn is_on_screen(&self) -> bool {
        self.screen.is_some()
    }

    pub fn is_complete(&self) -> bool {
        matches!(self.load, Load::Done)
    }

    // Removing videos while more pages load would shift those pages.
    pub fn can_change(&self) -> bool {
        matches!(self.load, Load::Done | Load::Failed) && !self.is_working()
    }

    pub(super) fn reload(&mut self, cx: &mut Context<Self>) {
        self.who = self.backend.youtube.account().identity();
        self.next = None;
        self.is_shifted = false;
        self.kind.on_reload();
        self.table.lines.clear();
        self.arrange(cx);
        self.load_more(cx);
    }

    pub fn load_anew(&mut self, cx: &mut Context<Self>) {
        if self.can_change() {
            self.reload(cx);
        }
    }

    fn load_again(&mut self, cx: &mut Context<Self>) {
        if self.is_working() {
            return;
        }
        if self.is_shifted { self.reload(cx) } else { self.load_more(cx) }
    }

    fn load_more(&mut self, cx: &mut Context<Self>) {
        let Some(who) = self.who.clone() else { return };
        let (backend, mut next) = (self.backend.clone(), self.next.clone());
        self.load = Load::Running(cx.spawn(async move |this, cx| {
            loop {
                let page = backend.run(K::load(backend.youtube.clone(), who.clone(), next.clone())).await;
                match this.update(cx, |this, cx| this.receive(page, cx)) {
                    Ok(Some(token)) => next = Some(token),
                    Ok(None) | Err(_) => return,
                }
            }
        }));
        cx.notify();
    }

    fn receive(&mut self, page: Found<K::Found>, cx: &mut Context<Self>) -> Option<String> {
        cx.notify();
        let (found, next) = match page {
            Ok(page) => page,
            Err(error) => {
                log::log!(unless_offline(&error, Level::Error), "{:?} didn't load: {error:#}", K::LIST);
                self.load = Load::Failed;
                return None;
            }
        };
        let mut known: HashSet<String> = self.table.lines.iter().map(|line| K::id(&line.row).to_owned()).collect();
        let rows = found.into_iter().map(|found| self.kind.row(found));
        let rows: Vec<_> = rows.filter(|row| known.insert(K::id(row).to_owned())).collect();
        // A page without anything new that still points to another one would load forever.
        self.next = next.filter(|_| !rows.is_empty() && self.table.lines.len() < MAX_ROWS);
        self.table.add(rows);
        self.arrange(cx);
        if self.next.is_none() {
            self.load = Load::Done;
            self.settle(cx);
            K::on_loaded(self, cx);
        }
        self.next.clone()
    }

    // For when the rows, the filters or the order are different.
    pub fn arrange(&mut self, cx: &mut Context<Self>) {
        let words: Vec<_> = self.input.read(cx).text().split_whitespace().map(str::to_lowercase).collect();
        let places = self.kind.arrange(&self.table, &words);
        self.table.show(places);
        self.summarize();
        cx.notify();
    }

    pub(super) fn summarize(&mut self) {
        self.summary = self.kind.summary(&self.table).into();
        self.summarize_selection();
    }

    fn summarize_selection(&mut self) {
        self.selection = K::selection(&self.table).into();
    }

    pub(super) fn selection(&self) -> &SharedString {
        &self.selection
    }

    // Every change of what is selected goes through here.
    pub(super) fn select(&mut self, change: impl FnOnce(&mut Table<K::Row>), cx: &mut Context<Self>) {
        if self.is_working() {
            return;
        }
        let before = self.table.selected_count();
        change(&mut self.table);
        if self.table.selected_count() != before {
            self.report = None;
        }
        self.summarize_selection();
        cx.notify();
    }

    pub(super) fn has_question(&self) -> bool {
        self.question.as_ref().is_some_and(Question::is_open)
    }

    fn has_dialog(&self) -> bool {
        self.has_question() || self.menu.as_ref().is_some_and(Menu::is_open)
    }

    fn dismiss(&mut self, _: &Dismiss, window: &mut Window, cx: &mut Context<Self>) {
        if self.has_question() {
            self.close_question(window, cx);
        } else if self.menu.as_ref().is_some_and(Menu::is_open) {
            self.close_menu(window, cx);
        } else if self.report.is_some() {
            self.close_report(cx);
        } else if self.table.selected_count() > 0 {
            self.select(Table::clear, cx);
        } else {
            cx.propagate();
        }
    }

    pub(super) fn close_report(&mut self, cx: &mut Context<Self>) {
        self.report = None;
        cx.notify();
    }

    fn move_focus(&mut self, is_forward: bool, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(question) = self.question.as_ref().filter(|question| question.is_open()) {
            question.next_control(window, cx);
            return;
        }
        self.close_menu(window, cx);
        if self.input.focus_handle(cx).is_focused(window) {
            window.focus(&self.input_stop, cx);
        }
        if is_forward {
            window.focus_next(cx)
        } else {
            window.focus_prev(cx)
        }
        if self.input_stop.is_focused(window) {
            window.focus(&self.input.focus_handle(cx), cx);
        }
        cx.notify();
    }

    fn click(&mut self, at: usize, event: &ClickEvent, cx: &mut Context<Self>) {
        let modifiers = event.modifiers();
        if modifiers.shift {
            self.select(|table| table.extend_to(at), cx);
        } else if modifiers.secondary(cx) {
            self.select(|table| table.toggle(at), cx);
        } else {
            self.go(at, cx);
        }
    }

    fn go(&self, at: usize, cx: &mut Context<Self>) {
        if let Some((row, _)) = self.table.get(at) {
            cx.emit(PageEvent::Go(K::subject(row).place()));
        }
    }

    // Finds out when the page comes on screen, and when it goes.
    fn follow_screen(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let state = window.use_keyed_state(K::LIST.title(), cx, |_, _| OnScreen);
        if self.screen.is_some() {
            return;
        }
        self.screen = Some(cx.observe_release(&state, |this, _, cx| {
            this.screen = None;
            K::on_hide(this, cx);
        }));
        cx.defer_in(window, |this, window, cx| {
            window.focus(&this.list_focus, cx);
            K::on_show(this, cx);
        });
    }

    fn render_controls(&self, width: f32, theme: &Theme, window: &Window, cx: &Context<Self>) -> Div {
        let input = div()
            .id("filter")
            .track_focus(&self.input_stop)
            .key_context(FILTER)
            .on_action(cx.listener(|this, _: &GoToList, window, cx| window.focus(&this.list_focus, cx)))
            .h(px(36.0))
            .w(px(width.min(280.0)))
            .flex_none()
            .px_3()
            .flex()
            .items_center()
            .gap_2()
            .rounded_full()
            .border_1()
            .border_color(if self.input.focus_handle(cx).is_focused(window) { theme.link } else { theme.outline })
            .child(Icon::Search.view(20.0, theme.text_secondary))
            .child(div().flex_1().min_w_0().h_full().child(self.input.clone()));
        let hover = theme.chip;
        let reload = focusable("reload", theme)
            .size(px(36.0))
            .flex()
            .items_center()
            .justify_center()
            .rounded_full()
            .hover(move |style| style.bg(hover))
            .tooltip(tooltip("Reload the list"))
            .aria_label("Reload the list")
            .child(Icon::Replay.view(20.0, theme.text))
            .on_click(cx.listener(|this, _, _, cx| this.load_anew(cx)));
        let summary = div()
            .flex()
            .items_center()
            .gap_2()
            .text_color(theme.text_secondary)
            .when(self.is_complete() || !self.table.lines.is_empty(), |line| line.child(self.summary.clone()))
            .when(matches!(self.load, Load::Running(_)), |line| line.child("Loading…"))
            .when(self.can_change(), |line| line.child(reload));
        let chips = self.kind.chips().into_iter().map(|chip| self.render_chip(chip, theme, window, cx));
        div()
            .w(px(width))
            .mx_auto()
            .flex_none()
            .pt_4()
            .pb_3()
            .flex()
            .flex_col()
            .gap_3()
            .child(div().flex().flex_wrap().items_center().gap_2().child(input).children(chips))
            .child(
                div()
                    .min_h(px(36.0))
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap_x_6()
                    .child(summary)
                    .children(self.render_undo(theme, cx)),
            )
            .children(self.kind.render_status(theme, cx))
    }

    fn render_undo(&self, theme: &Theme, cx: &Context<Self>) -> Option<Div> {
        if self.undo_text.is_empty() {
            return None;
        }
        let undo = focusable("undo", theme)
            .px_2()
            .rounded(px(4.0))
            .text_color(theme.link)
            .font_weight(FontWeight::MEDIUM)
            .hover(|style| style.underline())
            .child("Undo")
            .on_click(cx.listener(|this, _, window, cx| this.ask_to_undo(window, cx)));
        let line = div().flex().items_center().gap_1().text_color(theme.text_secondary).child(self.undo_text.clone());
        Some(line.when(self.can_change(), |line| line.child(undo)))
    }

    fn render_line(&self, at: usize, width: f32, window: &Window, cx: &Context<Self>) -> Option<Stateful<Div>> {
        let theme = cx.global::<Theme>();
        let (row, is_selected) = self.table.get(at)?;
        let has_cursor =
            self.table.cursor() == at && self.list_focus.is_focused(window) && window.last_input_was_keyboard();
        let subject = K::subject(row).clone();
        let hover = theme.chip;
        let mark =
            div().size(px(18.0)).flex().items_center().justify_center().rounded(px(3.0)).border_2().map(|mark| {
                if is_selected {
                    mark.bg(theme.link).border_color(theme.link).child(Icon::Check.view(16.0, theme.background))
                } else {
                    mark.border_color(theme.text_secondary)
                }
            });
        let checkbox = div()
            .id("select")
            .role(Role::CheckBox)
            .aria_label(K::name(row).clone())
            .aria_toggled(if is_selected { Toggled::True } else { Toggled::False })
            .w(px(CHECKBOX))
            .h_full()
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .child(mark)
            .on_click(cx.listener(move |this, event: &ClickEvent, _, cx| {
                cx.stop_propagation();
                let is_range = event.modifiers().shift;
                this.select(|table| if is_range { table.extend_to(at) } else { table.toggle(at) }, cx);
            }));
        let line = div()
            .id("line")
            .w(px(width))
            .h_full()
            .mx_auto()
            .pr_3()
            .flex()
            .items_center()
            .rounded(px(10.0))
            .border_2()
            .border_color(if has_cursor { theme.text } else { rgba(0) })
            .cursor_pointer()
            .when(is_selected, |line| line.bg(theme.link.opacity(0.16)))
            .when(!is_selected, |line| line.hover(move |style| style.bg(hover)))
            .on_click(cx.listener(move |this, event: &ClickEvent, _, cx| this.click(at, event, cx)))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |_, event: &MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                    cx.emit(PageEvent::Menu(subject.menu(event.position, cx)));
                }),
            )
            .child(checkbox)
            .child(self.kind.render_row(row, theme, cx).flex_1().min_w_0());
        Some(div().id(("row", at)).w_full().h(px(K::ROW_HEIGHT)).py(px(1.0)).child(line))
    }

    fn render_list(&self, theme: &Theme, cx: &Context<Self>) -> AnyElement {
        let page = div().size_full().flex().items_center().justify_center();
        if self.table.lines.is_empty() {
            return match self.load {
                Load::Waiting | Load::Running(_) => page.child(spinner(theme)),
                Load::Failed => {
                    let message = "This list didn't load. Check your internet connection.";
                    page.child(failure(message, theme, cx, Self::load_again))
                }
                Load::Done => page.child(notice(K::LIST.empty().into(), None, theme)),
            }
            .into_any_element();
        }
        if self.table.len() == 0 {
            return page.child(notice(K::LIST.no_match().into(), None, theme)).into_any_element();
        }
        let rows = cx.processor(|this, range: Range<usize>, window, cx| {
            let width = list_width(window, cx);
            range.filter_map(|at| this.render_line(at, width, window, cx)).collect::<Vec<_>>()
        });
        uniform_list("rows", self.table.len(), rows).track_scroll(&self.table.scroll).size_full().into_any_element()
    }

    fn render_signed_out(&self, theme: &Theme, cx: &Context<Self>) -> Div {
        let hover = theme.inverse;
        let button = focusable("sign-in", theme)
            .h(px(36.0))
            .px_4()
            .flex()
            .items_center()
            .rounded_full()
            .bg(theme.inverse)
            .text_color(theme.inverse_text)
            .font_weight(FontWeight::MEDIUM)
            .hover(move |style| style.bg(Hsla::from(hover).opacity(0.85)))
            .child(word(Word::SignIn, cx))
            .on_click(cx.listener(|_, _, _, cx| cx.emit(PageEvent::SignIn)));
        let text = match K::LIST {
            ListName::WatchLater => "Sign in to clean up your Watch later list.",
            ListName::Subscriptions => "Sign in to clean up your subscriptions.",
        };
        div()
            .size_full()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap_4()
            .child(notice("You're signed out".into(), Some(text.into()), theme))
            .child(button)
    }
}

impl<K: Kind> Focusable for Cleaner<K> {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.list_focus.clone()
    }
}

impl<K: Kind> Render for Cleaner<K> {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.follow_screen(window, cx);
        let theme = cx.global::<Theme>().clone();
        let page = div().size_full().flex().flex_col().track_focus(&self.focus).key_context(PAGE);
        if !self.backend.youtube.account().is_signed_in() {
            return page.child(self.render_signed_out(&theme, cx));
        }
        let list = div()
            .id("list")
            .relative()
            .flex_1()
            .min_h_0()
            .track_focus(&self.list_focus)
            .key_context(LIST)
            .on_action(cx.listener(|this, _: &Up, _, cx| this.step(-1, false, cx)))
            .on_action(cx.listener(|this, _: &Down, _, cx| this.step(1, false, cx)))
            .on_action(cx.listener(|this, _: &PageUp, _, cx| this.step(-PAGE_ROWS, false, cx)))
            .on_action(cx.listener(|this, _: &PageDown, _, cx| this.step(PAGE_ROWS, false, cx)))
            .on_action(cx.listener(|this, _: &First, _, cx| this.step(isize::MIN, false, cx)))
            .on_action(cx.listener(|this, _: &Last, _, cx| this.step(isize::MAX, false, cx)))
            .on_action(cx.listener(|this, _: &ExtendUp, _, cx| this.step(-1, true, cx)))
            .on_action(cx.listener(|this, _: &ExtendDown, _, cx| this.step(1, true, cx)))
            .on_action(cx.listener(|this, _: &ExtendPageUp, _, cx| this.step(-PAGE_ROWS, true, cx)))
            .on_action(cx.listener(|this, _: &ExtendPageDown, _, cx| this.step(PAGE_ROWS, true, cx)))
            .on_action(cx.listener(|this, _: &ExtendToFirst, _, cx| this.step(isize::MIN, true, cx)))
            .on_action(cx.listener(|this, _: &ExtendToLast, _, cx| this.step(isize::MAX, true, cx)))
            .on_action(cx.listener(|this, _: &Toggle, _, cx| {
                let at = this.table.cursor();
                this.select(|table| table.toggle(at), cx);
            }))
            .on_action(cx.listener(|this, _: &Open, _, cx| this.go(this.table.cursor(), cx)))
            .child(self.render_list(&theme, cx))
            .when(self.table.len() > 0, |list| list.children(page_scrollbar(&self.scroller(), cx)));
        page.on_action(cx.listener(|this, _: &SelectAll, _, cx| {
            if !this.has_dialog() {
                this.select(Table::select_all, cx);
            }
        }))
        .on_action(cx.listener(Self::dismiss))
        .on_action(cx.listener(|this, _: &Remove, window, cx| {
            if !this.has_dialog() {
                this.ask_to_remove(window, cx);
            }
        }))
        .on_action(cx.listener(|this, _: &NextControl, window, cx| this.move_focus(true, window, cx)))
        .on_action(cx.listener(|this, _: &PreviousControl, window, cx| this.move_focus(false, window, cx)))
        .on_action(cx.listener(|this, _: &MenuUp, _, cx| this.move_in_menu(-1, cx)))
        .on_action(cx.listener(|this, _: &MenuDown, _, cx| this.move_in_menu(1, cx)))
        .on_action(cx.listener(|this, _: &Choose, window, cx| this.choose_at_cursor(window, cx)))
        .child(self.render_controls(list_width(window, cx), &theme, window, cx))
        .child(list)
        .children(self.render_failure(&theme, cx))
        .children(self.render_bar(&theme, window, cx))
        .children(self.render_question(&theme, window, cx))
    }
}

impl<K: Kind> Cleaner<K> {
    fn step(&mut self, step: isize, is_extending: bool, cx: &mut Context<Self>) {
        self.select(|table| table.move_by(step, is_extending), cx);
    }

    fn render_failure(&self, theme: &Theme, cx: &Context<Self>) -> Option<Div> {
        let is_partial = matches!(self.load, Load::Failed) && !self.table.lines.is_empty();
        is_partial.then(|| {
            let message = "The rest of the list didn't load.";
            div().flex_none().py_3().child(failure(message, theme, cx, Self::load_again))
        })
    }
}

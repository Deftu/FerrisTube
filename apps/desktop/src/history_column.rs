use ferristube_innertube::{HistoryAction, HistorySearch, HistorySwitch, HistoryTools};
use gpui::prelude::*;
use gpui::{
    AnyElement, App, Context, Div, Empty, Entity, EventEmitter, FocusHandle, Focusable, FontWeight, KeyDownEvent,
    MouseButton, Stateful, Subscription, Window, div, px,
};

use crate::browser::open_in_browser;
use crate::confirm::Confirm;
use crate::form::focusable;
use crate::guide::page_width;
use crate::icons::Icon;
use crate::text_input::TextInput;
use crate::theme::Theme;

const WIDTH: f32 = 320.0;
const GAP: f32 = 24.0;
const BESIDE_FROM: f32 = 1040.0;

// What the website has beside the watch history: a search, and what clears or stops it.
pub struct HistoryColumn {
    tools: HistoryTools,
    // Until then it keeps its room, because nearly every history has them.
    has_loaded: bool,
    // Waits for YouTube's answer.
    pending: Option<usize>,
    input: Entity<TextInput>,
    // The input can't be a tab stop itself, so an empty element before it stands in for it.
    stop: FocusHandle,
    // What the list shows now.
    query: String,
    confirm: Entity<Confirm>,
    _input: Subscription,
}

pub enum HistoryEvent {
    // `HistoryColumn::search` has what for.
    Search,
    Change(HistorySwitch),
}

impl EventEmitter<HistoryEvent> for HistoryColumn {}

impl HistoryColumn {
    pub fn new(cx: &mut Context<Self>) -> Self {
        let input = cx.new(|cx| TextInput::new("Search watch history", cx));
        Self {
            tools: HistoryTools::default(),
            has_loaded: false,
            pending: None,
            stop: cx.focus_handle().tab_index(0).tab_stop(true),
            query: String::new(),
            confirm: cx.new(Confirm::new),
            _input: cx.observe(&input, |_, _, cx| cx.notify()),
            input,
        }
    }

    pub fn set_tools(&mut self, tools: HistoryTools, cx: &mut Context<Self>) {
        self.tools = tools;
        self.has_loaded = true;
        self.pending = None;
        cx.notify();
    }

    pub fn end_change(&mut self, cx: &mut Context<Self>) {
        self.pending = None;
        cx.notify();
    }

    pub fn clear_search(&mut self, cx: &mut Context<Self>) {
        self.query.clear();
        self.input.update(cx, |input, cx| input.set_text("", cx));
    }

    // The search that the list shows now.
    pub fn search(&self) -> Option<(HistorySearch, String)> {
        let search = self.tools.search.clone().filter(|_| !self.query.is_empty())?;
        Some((search, self.query.clone()))
    }

    fn has_tools(&self) -> bool {
        self.tools.search.is_some() || !self.tools.switches.is_empty() || !self.tools.links.is_empty()
    }

    // The room it takes beside the list. Nothing if it goes above it.
    pub fn side(&self, window: &Window, cx: &App) -> f32 {
        let is_wanted = self.has_tools() || !self.has_loaded;
        if is_wanted && page_width(window, cx) >= BESIDE_FROM { WIDTH + GAP } else { 0.0 }
    }

    fn submit(&mut self, cx: &mut Context<Self>) {
        let query = self.input.read(cx).text().trim().to_owned();
        if query != self.query {
            self.query = query;
            cx.emit(HistoryEvent::Search);
            cx.notify();
        }
    }

    fn ask(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(switch) = self.tools.switches.get(index).filter(|_| self.pending.is_none()).cloned() else { return };
        let this = cx.weak_entity();
        let question = switch.question.clone();
        let act = move |_: &mut Window, cx: &mut App| {
            let _ = this.update(cx, |this, cx| {
                // The page may have loaded again since, with other tokens.
                if this.tools.switches.get(index).is_some_and(|now| now.token == switch.token) {
                    this.pending = Some(index);
                    cx.emit(HistoryEvent::Change(switch.clone()));
                    cx.notify();
                }
            });
        };
        self.confirm.update(cx, |confirm, cx| confirm.ask(question, act, window, cx));
    }

    fn on_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if !self.input.focus_handle(cx).is_focused(window) {
            return;
        }
        match event.keystroke.key.as_str() {
            "enter" => self.submit(cx),
            "escape" if !self.input.read(cx).text().is_empty() => {
                self.input.update(cx, |input, cx| input.set_text("", cx));
                self.submit(cx);
            }
            // The page moves the focus on from here.
            "tab" => return window.focus(&self.stop, cx),
            _ => return,
        }
        cx.stop_propagation();
    }

    fn render_search(&self, theme: &Theme, window: &Window, cx: &Context<Self>) -> Stateful<Div> {
        let focus = self.input.focus_handle(cx);
        let line = if focus.is_focused(window) { theme.text } else { theme.outline };
        let hover = theme.chip_hover;
        let has_text = !self.input.read(cx).text().is_empty();
        let clear = div()
            .id("clear-search")
            .size(px(32.0))
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .rounded_full()
            .cursor_pointer()
            .hover(move |style| style.bg(hover))
            .child(Icon::Close.view(20.0, theme.text))
            .on_click(cx.listener(|this, _, _, cx| {
                this.input.update(cx, |input, cx| input.set_text("", cx));
                this.submit(cx);
            }));
        div()
            .id("history-search")
            .h(px(40.0))
            .flex()
            .items_center()
            .gap_3()
            .border_b_1()
            .border_color(line)
            .on_key_down(cx.listener(Self::on_key))
            .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                window.focus(&focus, cx);
                window.prevent_default();
            })
            .child(div().track_focus(&self.stop))
            .child(Icon::Search.view(24.0, theme.text))
            .child(div().flex_1().min_w_0().h_full().child(self.input.clone()))
            .when(has_text, |search| search.child(clear))
    }

    fn render_switch(&self, index: usize, switch: &HistorySwitch, theme: &Theme, cx: &Context<Self>) -> AnyElement {
        let icon = match switch.action {
            HistoryAction::Clear => Icon::Delete,
            HistoryAction::Pause => Icon::Pause,
            HistoryAction::Resume => Icon::Play,
        };
        line(("history-switch", index), icon, theme)
            .child(switch.label.clone())
            .when(self.pending == Some(index), |line| line.opacity(0.5))
            .on_click(cx.listener(move |this, _, window, cx| this.ask(index, window, cx)))
            .into_any_element()
    }
}

fn line(id: (&'static str, usize), icon: Icon, theme: &Theme) -> Stateful<Div> {
    let hover = theme.chip;
    focusable(id, theme)
        .h(px(40.0))
        .px_3()
        .flex()
        .items_center()
        .gap_3()
        .rounded_full()
        .font_weight(FontWeight::MEDIUM)
        .hover(move |style| style.bg(hover))
        .child(icon.view(24.0, theme.text))
}

impl Render for HistoryColumn {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if !self.has_tools() {
            return Empty.into_any_element();
        }
        if self.stop.is_focused(window) {
            cx.defer_in(window, |this, window, cx| window.focus(&this.input.focus_handle(cx), cx));
        }
        let theme = cx.global::<Theme>();
        let search = self.tools.search.as_ref().map(|_| self.render_search(theme, window, cx));
        let switches = self.tools.switches.iter().enumerate();
        let switches: Vec<_> = switches.map(|(index, switch)| self.render_switch(index, switch, theme, cx)).collect();
        let links = self.tools.links.iter().enumerate().map(|(index, link)| {
            let url = link.url.clone();
            line(("history-link", index), Icon::External, theme)
                .child(link.label.clone())
                .on_click(move |_, _, cx| open_in_browser(&url, cx))
        });
        let is_beside = self.side(window, cx) > 0.0;
        let buttons = div().flex().map(|buttons| if is_beside { buttons.flex_col() } else { buttons.flex_wrap() });
        div()
            .when(is_beside, |column| column.w(px(WIDTH)))
            .flex()
            .flex_col()
            .gap_4()
            .text_size(px(14.0))
            .line_height(px(20.0))
            .children(search)
            .child(buttons.children(switches).children(links))
            .child(self.confirm.clone())
            .into_any_element()
    }
}

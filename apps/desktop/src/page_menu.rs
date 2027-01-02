use std::rc::Rc;

use gpui::prelude::*;
use gpui::{
    App, Context, Empty, FocusHandle, KeyDownEvent, Pixels, Point, ScrollHandle, SharedString, Window, anchored,
    deferred, div, px,
};

use crate::icons::Icon;
use crate::motion::Presence;
use crate::popover::{Origin, card, popover, separator};
use crate::theme::Theme;

const ENTRY: f32 = 40.0;
const MARGIN: f32 = 8.0;
const DETAIL_WIDTH: f32 = 263.0;
const LONGEST: f32 = 320.0;
// Above a dialog, which can have a menu too.
const LAYER: usize = 4;
// By which others know that the keys belong to a menu.
pub const CONTEXT: &str = "PageMenu";

type Act = Rc<dyn Fn(&mut Window, &mut App)>;

pub struct MenuEntry {
    icon: Option<Icon>,
    label: SharedString,
    act: Act,
    is_marked: bool,
    starts_group: bool,
    is_on_website: bool,
    detail: Option<SharedString>,
    is_cut_off: bool,
}

impl MenuEntry {
    pub fn new(icon: Icon, label: impl Into<SharedString>, act: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        Self { icon: Some(icon), ..Self::choice(label, false, act) }
    }

    // One of a few, with a tick at the one that is on.
    pub fn choice(label: impl Into<SharedString>, is_on: bool, act: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        let icon = is_on.then_some(Icon::Check);
        Self {
            icon,
            label: label.into(),
            act: Rc::new(act),
            is_marked: false,
            starts_group: false,
            is_on_website: false,
            detail: None,
            is_cut_off: false,
        }
    }

    // On one line, for a label that somebody else wrote.
    pub fn cut_off(self) -> Self {
        Self { is_cut_off: true, ..self }
    }

    // One of a few that have icons of their own. The one that is on stands out.
    pub fn marked(self, is_marked: bool) -> Self {
        Self { is_marked, ..self }
    }

    // It opens in the browser, and says so.
    pub fn on_website(self) -> Self {
        Self { is_on_website: true, ..self }
    }

    pub fn with_detail(self, detail: Option<SharedString>) -> Self {
        Self { detail, ..self }
    }

    // With a line above it, unless it's the first.
    pub fn starting_group(self) -> Self {
        Self { starts_group: true, ..self }
    }
}

// A menu that also works with the keyboard.
pub struct PageMenu {
    presence: Presence,
    position: Point<Pixels>,
    entries: Vec<MenuEntry>,
    cursor: Option<usize>,
    scroll: ScrollHandle,
    focus: FocusHandle,
    // What had the focus before.
    back: Option<FocusHandle>,
}

impl PageMenu {
    pub fn new(cx: &mut Context<Self>) -> Self {
        Self {
            presence: Presence::hidden(),
            position: Point::default(),
            entries: Vec::new(),
            cursor: None,
            scroll: ScrollHandle::new(),
            focus: cx.focus_handle(),
            back: None,
        }
    }

    pub fn open(
        &mut self,
        position: Point<Pixels>,
        entries: Vec<MenuEntry>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if entries.is_empty() {
            return;
        }
        self.position = position;
        self.entries = entries;
        self.cursor = window.last_input_was_keyboard().then_some(0);
        self.scroll = ScrollHandle::new();
        if !self.focus.is_focused(window) {
            self.back = window.focused(cx);
        }
        self.presence = Presence::opening();
        window.focus(&self.focus, cx);
        cx.notify();
    }

    pub fn is_shown(&self) -> bool {
        self.presence.is_shown()
    }

    // For when what it's about is gone.
    pub fn drop_entries(&mut self, cx: &mut Context<Self>) {
        self.presence.set(false);
        cx.notify();
    }

    fn close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.presence.is_shown() {
            self.drop_entries(cx);
            if let Some(back) = self.back.take() {
                window.focus(&back, cx);
            }
        }
    }

    fn choose(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(act) = self.entries.get(index).filter(|_| self.presence.is_shown()).map(|entry| entry.act.clone())
        else {
            return;
        };
        self.close(window, cx);
        // It may open another menu here.
        window.defer(cx, move |window, cx| act(window, cx));
    }

    fn on_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let last = self.entries.len().saturating_sub(1);
        let cursor = match event.keystroke.key.as_str() {
            "down" => self.cursor.map_or(0, |cursor| if cursor == last { 0 } else { cursor + 1 }),
            "up" => self.cursor.map_or(last, |cursor| cursor.checked_sub(1).unwrap_or(last)),
            "home" => 0,
            "end" => last,
            "enter" | "space" => {
                if let Some(cursor) = self.cursor {
                    self.choose(cursor, window, cx);
                }
                return cx.stop_propagation();
            }
            "escape" | "tab" => {
                self.close(window, cx);
                return cx.stop_propagation();
            }
            _ => return,
        };
        self.cursor = Some(cursor);
        self.scroll.scroll_to_item(cursor);
        cx.stop_propagation();
        cx.notify();
    }
}

impl Render for PageMenu {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(look) = self.presence.look(cx) else { return Empty.into_any_element() };
        let theme = cx.global::<Theme>();
        let has_icons = self.entries.iter().any(|entry| entry.icon.is_some());
        let entries = self.entries.iter().enumerate().map(|(index, entry)| {
            let (hover, pressed) = (theme.chip, theme.chip_hover);
            let starts_group = index > 0 && entry.starts_group;
            let row = div()
                .id(("menu-entry", index))
                .min_h(px(ENTRY))
                .flex_none()
                .px_4()
                .flex()
                .items_center()
                .gap_3()
                .cursor_pointer()
                .when(entry.is_marked, |row| row.bg(hover))
                .when(self.cursor == Some(index), |row| row.bg(pressed))
                .hover(move |style| style.bg(hover))
                .active(move |style| style.bg(pressed))
                .when(has_icons, |row| {
                    let icon = entry.icon.map(|icon| icon.view(24.0, theme.text));
                    row.child(div().size(px(24.0)).flex_none().children(icon))
                })
                .map(|row| match entry.detail.clone() {
                    None if entry.is_cut_off => {
                        row.child(div().max_w(px(LONGEST)).truncate().child(entry.label.clone()))
                    }
                    None => row.child(entry.label.clone()),
                    Some(detail) => row.py_3().child(div().max_w(px(DETAIL_WIDTH)).child(entry.label.clone()).child(
                        div().text_size(px(12.0)).line_height(px(18.0)).text_color(theme.text_secondary).child(detail),
                    )),
                })
                .when(entry.is_on_website, |row| {
                    let mark = Icon::External.view(16.0, theme.text_secondary);
                    row.child(div().flex_1().min_w_0()).child(mark)
                })
                .on_click(cx.listener(move |this, _, window, cx| this.choose(index, window, cx)));
            div().flex_none().when(starts_group, |part| part.child(separator(theme.outline))).child(row)
        });
        let menu = div()
            .id("page-menu")
            .occlude()
            .min_w(px(200.0))
            .max_h(window.viewport_size().height - px(2.0 * MARGIN))
            .flex()
            .flex_col()
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .py_2()
            .text_size(px(14.0))
            .line_height(px(20.0))
            .text_color(theme.text)
            .on_mouse_down_out(cx.listener(|this, _, window, cx| this.close(window, cx)))
            .children(entries);
        let card = card(theme);
        let menu = popover(look, Origin::Mouse(self.position), card, menu);
        let menu = anchored().position(self.position).snap_to_window_with_margin(px(MARGIN)).child(menu);
        div()
            .track_focus(&self.focus)
            .key_context(CONTEXT)
            .on_key_down(cx.listener(Self::on_key))
            .child(deferred(menu).with_priority(LAYER))
            .into_any_element()
    }
}

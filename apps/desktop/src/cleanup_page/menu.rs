use std::ops::Range;
use std::rc::Rc;

use gpui::prelude::*;
use gpui::{
    AnyElement, Context, Div, FocusHandle, Hsla, Role, ScrollStrategy, SharedString, Stateful, UniformListScrollHandle,
    Window, anchored, deferred, div, point, px, uniform_list,
};

use super::cleaner::Cleaner;
use super::keys::MENU;
use super::kind::Kind;
use crate::form::focusable;
use crate::icons::Icon;
use crate::motion::Presence;
use crate::popover::{Origin, card, popover};
use crate::theme::Theme;

const HEIGHT: f32 = 32.0;
const WIDTH: f32 = 264.0;
const ENTRY: f32 = 36.0;
const MAX_ENTRIES: usize = 10;

pub struct Chip {
    pub id: &'static str,
    pub label: SharedString,
    pub is_set: bool,
}

pub struct Entry<K> {
    pub name: SharedString,
    pub detail: Option<SharedString>,
    pub is_chosen: bool,
    pub choose: Rc<dyn Fn(&mut K)>,
}

impl<K> Entry<K> {
    pub fn new(name: impl Into<SharedString>, is_chosen: bool, choose: impl Fn(&mut K) + 'static) -> Self {
        Self { name: name.into(), detail: None, is_chosen, choose: Rc::new(choose) }
    }
}

pub struct Menu<K> {
    chip: &'static str,
    entries: Vec<Entry<K>>,
    cursor: usize,
    scroll: UniformListScrollHandle,
    focus: FocusHandle,
    presence: Presence,
}

impl<K: Kind> Menu<K> {
    pub fn is_open(&self) -> bool {
        self.presence.is_shown()
    }
}

impl<K: Kind> Cleaner<K> {
    fn open_menu(&mut self, chip: &'static str, window: &mut Window, cx: &mut Context<Self>) {
        let entries = self.kind.entries(chip, &self.table);
        let cursor = entries.iter().position(|entry| entry.is_chosen).unwrap_or(0);
        let scroll = UniformListScrollHandle::new();
        scroll.scroll_to_item(cursor, ScrollStrategy::Center);
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        self.menu = Some(Menu { chip, entries, cursor, scroll, focus, presence: Presence::opening() });
        cx.notify();
    }

    pub(super) fn close_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(menu) = self.menu.as_mut().filter(|menu| menu.is_open()) {
            menu.presence.set(false);
            window.focus(&self.list_focus, cx);
            cx.notify();
        }
    }

    pub(super) fn move_in_menu(&mut self, step: isize, cx: &mut Context<Self>) {
        let Some(menu) = &mut self.menu else { return };
        menu.cursor = (menu.cursor as isize + step).rem_euclid(menu.entries.len().max(1) as isize) as usize;
        menu.scroll.scroll_to_item(menu.cursor, ScrollStrategy::Nearest);
        cx.notify();
    }

    pub(super) fn choose_at_cursor(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(cursor) = self.menu.as_ref().map(|menu| menu.cursor) {
            self.choose(cursor, window, cx);
        }
    }

    fn choose(&mut self, at: usize, window: &mut Window, cx: &mut Context<Self>) {
        let menu = self.menu.as_ref().filter(|menu| menu.is_open());
        let Some(choose) = menu.and_then(|menu| menu.entries.get(at)).map(|entry| entry.choose.clone()) else {
            return;
        };
        choose(&mut self.kind);
        self.close_menu(window, cx);
        self.arrange(cx);
        self.table.go_to_top();
    }

    pub(super) fn render_chip(&self, chip: Chip, theme: &Theme, window: &Window, cx: &Context<Self>) -> Stateful<Div> {
        let (background, hover, text) = if chip.is_set {
            (theme.inverse.into(), Hsla::from(theme.inverse).opacity(0.85), theme.inverse_text)
        } else {
            (Hsla::from(theme.chip), theme.chip_hover.into(), theme.text)
        };
        let id = chip.id;
        focusable(id, theme)
            .role(Role::ComboBox)
            .relative()
            .h(px(HEIGHT))
            .pl(px(10.0))
            .pr_1()
            .flex()
            .items_center()
            .gap_1()
            .rounded(px(8.0))
            .bg(background)
            .text_color(text)
            .hover(move |style| style.bg(hover))
            .child(div().max_w(px(220.0)).truncate().child(chip.label))
            .child(Icon::ExpandMore.view(18.0, text))
            .on_click(cx.listener(move |this, _, window, cx| this.open_menu(id, window, cx)))
            .children(
                self.menu.as_ref().filter(|menu| menu.chip == id).and_then(|_| self.render_menu(theme, window, cx)),
            )
    }

    fn render_menu(&self, theme: &Theme, window: &Window, cx: &Context<Self>) -> Option<AnyElement> {
        let menu = self.menu.as_ref()?;
        let look = menu.presence.look(cx)?;
        let view = window.viewport_size();
        let count = menu.entries.len();
        let height = ENTRY * count.min(MAX_ENTRIES) as f32;
        let entries = uniform_list(
            "entries",
            count,
            cx.processor(|this, range: Range<usize>, _, cx| {
                let theme = cx.global::<Theme>();
                range.filter_map(|at| this.render_entry(at, theme, cx)).collect::<Vec<_>>()
            }),
        )
        .track_scroll(&menu.scroll)
        .size_full();
        let list = div()
            .id("menu")
            .occlude()
            .track_focus(&menu.focus)
            .key_context(MENU)
            .w(px(WIDTH))
            .h(px(height + 18.0))
            .py_2()
            .border_1()
            .text_color(theme.text)
            .child(entries);
        // Takes the click that closes the menu, so that it doesn't also press what is behind.
        let shield = (!look.is_leaving).then(|| {
            let shield =
                div().occlude().w(view.width).h(view.height).on_any_mouse_down(cx.listener(|this, _, window, cx| {
                    cx.stop_propagation();
                    window.prevent_default();
                    this.close_menu(window, cx);
                }));
            deferred(anchored().position(point(px(0.0), px(0.0))).child(shield)).with_priority(1)
        });
        let card = card(theme);
        let menu = popover(look, Origin::TOP_LEFT, card, list);
        let menu = deferred(anchored().snap_to_window_with_margin(px(8.0)).child(menu)).with_priority(2);
        Some(div().absolute().top(px(HEIGHT + 2.0)).left_0().children(shield).child(menu).into_any_element())
    }

    fn render_entry(&self, at: usize, theme: &Theme, cx: &Context<Self>) -> Option<Stateful<Div>> {
        let menu = self.menu.as_ref()?;
        let entry = menu.entries.get(at)?;
        let (hover, pressed) = (theme.chip, theme.chip_hover);
        let mark = entry.is_chosen.then(|| Icon::Check.view(20.0, theme.text));
        Some(
            div()
                .id(("entry", at))
                .w_full()
                .h(px(ENTRY))
                .pl_3()
                .pr_4()
                .flex()
                .items_center()
                .gap_3()
                .cursor_pointer()
                .when(menu.cursor == at, |entry| entry.bg(hover))
                .hover(move |style| style.bg(hover))
                .active(move |style| style.bg(pressed))
                .child(div().size(px(20.0)).flex_none().children(mark))
                .child(div().flex_1().min_w_0().truncate().child(entry.name.clone()))
                .children(entry.detail.clone().map(|text| div().text_color(theme.text_secondary).child(text)))
                .on_click(cx.listener(move |this, _, window, cx| {
                    cx.stop_propagation();
                    this.choose(at, window, cx);
                })),
        )
    }
}

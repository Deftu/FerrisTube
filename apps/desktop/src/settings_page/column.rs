use ferristube_backend::{Word, word};
use gpui::prelude::*;
use gpui::{Context, Div, FontWeight, KeyDownEvent, MouseButton, Role, Stateful, Window, div, px};

use super::extension_page::MAIN_SWITCH;
use super::pages::Page;
use super::rows::small;
use super::{MARGIN, SettingsPage};
use crate::autoscroll::Scroller;
use crate::extensions::is_on;
use crate::fonts::Headline;
use crate::form::focusable;
use crate::icons::Icon;
use crate::scrollbar::scrollbar;
use crate::settings::Settings;
use crate::theme::Theme;
use crate::tooltip::tooltip;
use crate::top_bar::{UPDATE, update_dot};
use crate::updates::Updates;

const WIDTH: f32 = 264.0;

impl SettingsPage {
    pub(super) fn render_column(&self, theme: &Theme, window: &Window, cx: &Context<Self>) -> Div {
        let is_searching = self.search.is_active(cx);
        let entries = div()
            .id("settings-column")
            .size_full()
            .overflow_y_scroll()
            .track_scroll(&self.column_scroll)
            .flex()
            .flex_col()
            .gap_1()
            .px_3()
            .pb_6();
        let entries = if !is_searching {
            entries.children(self.render_entries(theme, cx))
        } else if self.search.found.is_empty() {
            entries.child(div().px_3().py_2().text_color(theme.text_secondary).child("No settings found"))
        } else {
            entries.children(self.render_found(theme, cx))
        };
        div()
            .when(self.is_narrow, |column| column.w_full().flex_1().min_h_0())
            .when(!self.is_narrow, |column| column.flex_none().w(px(WIDTH)).h_full())
            .flex()
            .flex_col()
            .child(
                div()
                    .flex_none()
                    .px(px(MARGIN))
                    .pt(px(if self.is_narrow { 16.0 } else { MARGIN }))
                    .pb_3()
                    .text_size(px(24.0))
                    .line_height(px(32.0))
                    .headline()
                    .child(word(Word::Settings, cx)),
            )
            .child(self.render_search(is_searching, theme, window, cx))
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .child(entries)
                    .child(scrollbar(&Scroller::Page(self.column_scroll.clone()))),
            )
    }

    fn render_search(&self, is_searching: bool, theme: &Theme, window: &Window, cx: &Context<Self>) -> Div {
        let hover = theme.chip;
        self.search
            .field
            .view(true, theme, window, cx)
            .flex_none()
            .mx_3()
            .mb_3()
            .pl_3()
            .pr_1()
            .gap_3()
            .on_key_down(cx.listener(Self::on_search_key))
            .child(Icon::Search.view(20.0, theme.text_secondary))
            .child(div().flex_1().min_w_0().h_full().child(self.search.field.input.clone()))
            .when(is_searching, |field| {
                field.child(
                    div()
                        .id("clear-settings-search")
                        .size(px(32.0))
                        .flex()
                        .flex_none()
                        .items_center()
                        .justify_center()
                        .rounded_full()
                        .cursor_pointer()
                        .hover(move |style| style.bg(hover))
                        .tooltip(tooltip("Clear search query"))
                        .child(Icon::Close.view(20.0, theme.text))
                        .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
                        .on_click(cx.listener(|this, _, _, cx| this.clear_search(cx))),
                )
            })
    }

    fn on_search_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if event.keystroke.modifiers.modified() {
            return;
        }
        let step = match event.keystroke.key.as_str() {
            "down" => 1,
            "up" => -1,
            "enter" => {
                if let Some(&setting) = self.search.found.get(self.search.chosen) {
                    self.jump(setting, window, cx);
                }
                cx.stop_propagation();
                return;
            }
            _ => return,
        };
        cx.stop_propagation();
        if self.search.is_active(cx) {
            self.search.choose(step);
            self.column_scroll.scroll_to_item(self.search.chosen);
            cx.notify();
        } else if step > 0 {
            window.focus(&self.pages[self.open].focus, cx);
        }
    }

    fn render_entries(&self, theme: &Theme, cx: &Context<Self>) -> impl Iterator<Item = Div> {
        let first_extension = self.pages.iter().position(|entry| entry.page.extension().is_some());
        self.pages.iter().enumerate().map(move |(index, entry)| {
            let is_last_part = matches!(entry.page, Page::About);
            div()
                .flex_none()
                .when(first_extension == Some(index), |part| {
                    part.child(
                        div()
                            .px_3()
                            .pt_4()
                            .pb_2()
                            .text_color(theme.text_secondary)
                            .font_weight(FontWeight::MEDIUM)
                            .child("Extensions"),
                    )
                })
                .when(is_last_part, |part| part.child(div().mx_3().my_3().h(px(1.0)).bg(theme.outline)))
                .child(self.render_entry(index, theme, cx))
        })
    }

    fn render_entry(&self, index: usize, theme: &Theme, cx: &Context<Self>) -> Stateful<Div> {
        let entry = &self.pages[index];
        let is_open = index == self.open && !self.is_narrow;
        // Like tabs: Tab goes past them, and the arrows go through them.
        let is_stop = self.is_narrow || is_open;
        let saved = &cx.global::<Settings>().extensions;
        let state = entry.page.extension().map(|info| if is_on(info, saved) { "On" } else { "Off" });
        let has_update = matches!(entry.page, Page::About) && Updates::of(cx).read(cx).has_news();
        let hover = theme.chip;
        focusable(("settings-entry", index), theme)
            .track_focus(&entry.focus.clone().tab_stop(is_stop))
            .role(Role::Tab)
            .aria_label(entry.page.name())
            .aria_selected(is_open)
            .w_full()
            .h(px(44.0))
            .px(px(10.0))
            .flex()
            .items_center()
            .gap_4()
            .rounded(px(10.0))
            .when(is_open, |entry| entry.bg(theme.chip).font_weight(FontWeight::MEDIUM))
            .when(!is_open, |entry| entry.hover(move |style| style.bg(hover)))
            .child(entry.page.icon().view(24.0, theme.text))
            .child(div().flex_1().min_w_0().truncate().child(entry.page.name()))
            .children(state.map(|state| small(state, theme).flex_none().font_weight(FontWeight::NORMAL)))
            .when(has_update, |entry| entry.aria_description(UPDATE).child(update_dot(theme)))
            .on_click(cx.listener(move |this, _, window, cx| this.open_entry(index, window, cx)))
            .on_key_down(cx.listener(move |this, event: &KeyDownEvent, window, cx| {
                if event.keystroke.modifiers.modified() {
                    return;
                }
                let next = match event.keystroke.key.as_str() {
                    "up" => index.checked_sub(1),
                    "down" => Some(index + 1),
                    _ => return,
                };
                cx.stop_propagation();
                if let Some(next) = next.filter(|next| *next < this.pages.len()) {
                    this.move_to_entry(next, window, cx);
                }
            }))
    }

    fn render_found(&self, theme: &Theme, cx: &Context<Self>) -> impl Iterator<Item = Stateful<Div>> {
        let found = self.search.found.iter().enumerate();
        found.filter_map(move |(index, &setting)| {
            let known = self.search.setting(setting)?;
            let page = self.pages.get(known.page)?.page;
            let hover = theme.chip;
            let row = div()
                .id(("found-setting", index))
                .min_h(px(52.0))
                .px_3()
                .py_2()
                .flex()
                .items_center()
                .gap_4()
                .rounded(px(10.0))
                .cursor_pointer()
                .hover(move |style| style.bg(hover))
                .when(index == self.search.chosen, |row| row.bg(hover))
                .child(page.icon().view(24.0, theme.text))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(known.name)
                        .child(small(if known.id == MAIN_SWITCH { "Extension" } else { page.name() }, theme)),
                )
                .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.search.chosen = index;
                    this.jump(setting, window, cx);
                }));
            Some(row)
        })
    }
}

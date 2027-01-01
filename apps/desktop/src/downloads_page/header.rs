use ferristube_backend::{Word, word};
use gpui::prelude::*;
use gpui::{ClickEvent, Context, Div, Focusable, KeyDownEvent, MouseButton, Stateful, Window, div, px};

use super::{DownloadsPage, MARGIN, WIDEST};
use crate::buttons::{BUTTON_ICON, pill};
use crate::fonts::Headline;
use crate::icons::Icon;
use crate::theme::Theme;
use crate::tooltip::tooltip;

const FIELD: f32 = 280.0;

impl DownloadsPage {
    pub(super) fn render_header(&self, theme: &Theme, window: &Window, cx: &Context<Self>) -> Div {
        let title = div()
            .flex_1()
            .min_w(px(160.0))
            .child(div().text_size(px(28.0)).line_height(px(38.0)).headline().child("Downloads"))
            .child(div().h(px(20.0)).text_color(theme.text_secondary).child(self.summary.clone()));
        let sort = pill("sort-downloads", theme)
            .tooltip(tooltip(word(Word::SortBy, cx)))
            .child(Icon::Sort.view(BUTTON_ICON, theme.text))
            .child(self.sort.name())
            .on_click(cx.listener(|this, event: &ClickEvent, window, cx| {
                this.open_sort_menu(event.position(), window, cx);
            }));
        let tools = (!self.texts.is_empty())
            .then(|| div().flex().items_center().gap_3().child(self.render_search(theme, window, cx)).child(sort));
        div()
            .flex_none()
            .w_full()
            .max_w(px(WIDEST))
            .mx_auto()
            .px(px(MARGIN))
            .pt(px(MARGIN))
            .pb_2()
            .child(div().flex().flex_wrap().items_center().gap_3().child(title).children(tools))
    }

    fn render_search(&self, theme: &Theme, window: &Window, cx: &Context<Self>) -> Stateful<Div> {
        let focus = self.search.focus_handle(cx);
        let line = if focus.is_focused(window) { theme.link } else { theme.outline };
        let hover = theme.chip;
        let clear = div()
            .id("clear-search")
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
            .on_click(cx.listener(|this, _, _, cx| this.clear_search(cx)));
        div()
            .id("search-downloads")
            .h(px(40.0))
            .w(px(FIELD))
            .pl_4()
            .pr_1()
            .flex()
            .items_center()
            .gap_3()
            .rounded_full()
            .border_1()
            .border_color(line)
            .on_key_down(cx.listener(Self::on_search_key))
            .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                window.focus(&focus, cx);
                window.prevent_default();
            })
            .child(div().track_focus(&self.search_stop))
            .child(Icon::Search.view(20.0, theme.text_secondary))
            .child(div().flex_1().min_w_0().h_full().child(self.search.clone()))
            .when(self.is_searching(cx), |field| field.child(clear))
    }

    fn on_search_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        match event.keystroke.key.as_str() {
            "escape" if self.is_searching(cx) => self.clear_search(cx),
            "down" if !self.lines.is_empty() => window.focus(&self.focus, cx),
            // The page moves the focus on from here.
            "tab" => return window.focus(&self.search_stop, cx),
            _ => return,
        }
        cx.stop_propagation();
    }
}

use ferristube_backend::downloads::fraction;
use ferristube_ui::downloads::Kind;
use gpui::prelude::*;
use gpui::{
    ClickEvent, Context, FontWeight, MouseButton, MouseDownEvent, ObjectFit, SharedString, Stateful, Window, div, img,
    px, relative, transparent_black,
};
use gpui::{Div, Point};

use super::deed::{Deed, Stop};
use super::{BUTTON, DownloadsPanel, ROW, Row};
use crate::form::focusable;
use crate::theme::Theme;
use crate::tooltip::tooltip;

const PICTURE: f32 = 96.0;
const PICTURE_HEIGHT: f32 = 54.0;

impl DownloadsPanel {
    pub(super) fn render_row(&self, row: &Row, theme: &Theme, window: &Window, cx: &Context<Self>) -> Stateful<Div> {
        let text = &row.text;
        let id = text.item.id;
        let export = self.list.read(cx).export_of(id).map(|export| export.percent());
        let facts = match export {
            Some(percent) => SharedString::from(format!("Saving as a file • {percent}%")),
            None => text.facts.clone(),
        };
        let bar = match (text.kind, export) {
            (_, Some(percent)) => Some((percent as f32 / 100.0, theme.link)),
            (Kind::Running, _) => Some((fraction(&text.item).unwrap_or(0.0), theme.link)),
            (Kind::Paused, _) if !text.is_problem() => fraction(&text.item).map(|part| (part, theme.text_secondary)),
            _ => None,
        };
        let picture = text.item.thumbnail.clone().map(|picture| {
            let picture = img(picture).size_full().rounded(px(6.0));
            picture.object_fit(ObjectFit::Cover)
        });
        let picture =
            div().w(px(PICTURE)).h(px(PICTURE_HEIGHT)).flex_none().rounded(px(6.0)).bg(theme.chip).children(picture);
        let words = div()
            .flex_1()
            .min_w_0()
            .child(div().truncate().font_weight(FontWeight::MEDIUM).child(text.title.clone()))
            .children(bar.map(|(part, color)| {
                div()
                    .my_1()
                    .w_full()
                    .h(px(4.0))
                    .rounded_full()
                    .bg(theme.chip_hover)
                    .child(div().h_full().w(relative(part)).rounded_full().bg(color))
            }))
            .child(
                div()
                    .text_size(px(12.0))
                    .line_height(px(18.0))
                    .text_color(theme.text_secondary)
                    .map(|facts| match text.is_problem() {
                        true => facts.line_clamp(3).text_ellipsis(),
                        false => facts.truncate(),
                    })
                    .child(facts),
            );
        let deeds = Deed::of(text.kind, export.is_some()).iter().filter(|deed| **deed != Deed::Play);
        let buttons = deeds.map(|deed| self.render_button(Stop::Row(id, *deed), *deed, theme, window, cx));
        let is_finished = text.kind == Kind::Finished;
        let play = Stop::Row(id, Deed::Play);
        let hover = theme.chip;
        let ring = if self.is_at(play, window) { theme.text.into() } else { transparent_black() };
        div()
            .id(text.key.clone())
            .absolute()
            .left_0()
            .right_0()
            .top(px(row.top.value()))
            .h(px(ROW))
            .px(px(14.0))
            .flex()
            .items_center()
            .gap_3()
            .border_2()
            .border_color(ring)
            // Rows cross each other when one has finished.
            .bg(theme.menu)
            .when(is_finished, |row| {
                row.cursor_pointer()
                    .hover(move |style| style.bg(hover))
                    .on_click(cx.listener(move |this, _, window, cx| this.act(play, Point::default(), window, cx)))
                    .on_mouse_down(
                        MouseButton::Right,
                        cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                            this.act(Stop::Row(id, Deed::More), event.position, window, cx);
                        }),
                    )
            })
            .child(picture)
            .child(words)
            .child(div().flex().flex_none().children(buttons))
    }

    fn render_button(
        &self,
        stop: Stop,
        deed: Deed,
        theme: &Theme,
        window: &Window,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let hover = theme.chip_hover;
        focusable(deed.name(), theme)
            .tab_stop(false)
            .size(px(BUTTON))
            .flex()
            .items_center()
            .justify_center()
            .rounded_full()
            .hover(move |style| style.bg(hover))
            .when(self.is_at(stop, window), |button| button.border_color(theme.text))
            .aria_label(deed.label(cx))
            .tooltip(tooltip(deed.label(cx)))
            .child(deed.icon().view(24.0, theme.text))
            .on_click(cx.listener(move |this, event: &ClickEvent, window, cx| {
                cx.stop_propagation();
                this.act(stop, event.position(), window, cx);
            }))
    }
}

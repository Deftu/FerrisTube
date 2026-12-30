use std::ops::Range;

use ferristube_innertube::Chapter;
use ferristube_ui::theme::Theme;
use gpui::prelude::*;
use gpui::{Context, FontWeight, ObjectFit, Role, SharedString, Window, div, img, px, uniform_list};

use super::{Watch, WatchEvent};

const ROW: f32 = 72.0;
const PICTURE: (f32, f32) = (99.0, 56.0);

impl Watch {
    pub(super) fn render_chapters(&self, window: &Window, cx: &Context<Self>) -> impl IntoElement + use<> {
        let rows = cx.processor(|this, range: Range<usize>, _, cx: &mut Context<Self>| {
            let theme = cx.global::<Theme>();
            let pressed = theme.chip;
            let chapters = this.chapters().get(range.clone()).unwrap_or_default().iter().zip(range);
            let row = |(chapter, index): (&Chapter, usize)| {
                let start = chapter.start;
                div()
                    .id(index)
                    .role(Role::Button)
                    .aria_label(SharedString::from(chapter.title.clone()))
                    .w_full()
                    .h(px(ROW))
                    .px_4()
                    .flex()
                    .items_center()
                    .gap_3()
                    .active(move |row| row.bg(pressed))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.close_panel(cx);
                        cx.emit(WatchEvent::Seek(start));
                    }))
                    .child(
                        div().flex_none().w(px(PICTURE.0)).h(px(PICTURE.1)).rounded(px(8.0)).bg(theme.chip).children(
                            chapter
                                .thumbnail
                                .clone()
                                .map(|picture| img(picture).size_full().rounded(px(8.0)).object_fit(ObjectFit::Cover)),
                        ),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .items_start()
                            .gap_1()
                            .child(
                                div()
                                    .w_full()
                                    .truncate()
                                    .text_size(px(14.0))
                                    .font_weight(FontWeight::MEDIUM)
                                    .child(chapter.title.clone()),
                            )
                            .child(div().text_size(px(12.0)).text_color(theme.link).child(chapter.time.clone())),
                    )
            };
            chapters.map(row).collect::<Vec<_>>()
        });
        uniform_list("chapters", self.chapters().len(), rows).size_full().pb(window.insets().safe_area.bottom)
    }
}

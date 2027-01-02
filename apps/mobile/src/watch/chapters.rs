use std::ops::Range;

use ferristube_innertube::Chapter;
use ferristube_text as text;
use ferristube_tidy::Part;
use ferristube_ui::icons::Icon;
use ferristube_ui::theme::Theme;
use gpui::prelude::*;
use gpui::{Context, FontWeight, ObjectFit, Role, SharedString, Window, div, img, px, uniform_list};

use super::{Watch, WatchEvent};
use crate::letters::Grows;
use crate::press::Touchable;
use crate::tools::hides;

const ROW: f32 = 72.0;
const REPEAT: f32 = 40.0;
const PICTURE: (f32, f32) = (99.0, 56.0);

impl Watch {
    pub(super) fn render_chapters(&self, window: &Window, cx: &Context<Self>) -> impl IntoElement + use<> {
        let rows = cx.processor(|this, range: Range<usize>, _, cx: &mut Context<Self>| {
            let theme = cx.global::<Theme>();
            let can_repeat = !hides(Part::SectionLoop, cx);
            let chapters = this.chapters().get(range.clone()).unwrap_or_default().iter().zip(range);
            let row = |(chapter, index): (&Chapter, usize)| {
                let start = chapter.start;
                div()
                    .id(index)
                    .role(Role::Button)
                    .aria_label(SharedString::from(chapter.title.clone()))
                    .w_full()
                    .tall(ROW)
                    .px_4()
                    .flex()
                    .items_center()
                    .gap_3()
                    .ripples(theme)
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
                    .when(can_repeat, |row| {
                        let is_repeated = this.repeated == Some(start);
                        let color = if is_repeated { theme.link } else { theme.text };
                        let button = div()
                            .id("repeat-chapter")
                            .role(Role::Button)
                            .aria_label(text::player::REPEAT.get())
                            .aria_selected(is_repeated)
                            .flex_none()
                            .size(px(REPEAT))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded_full()
                            .lights_up(theme);
                        row.child(button.child(Icon::Loop.view(22.0, color)).on_click(cx.listener(
                            move |_, _, _, cx| {
                                cx.stop_propagation();
                                cx.emit(WatchEvent::Repeat(start));
                            },
                        )))
                    })
            };
            chapters.map(row).collect::<Vec<_>>()
        });
        uniform_list("chapters", self.chapters().len(), rows).size_full().pb(window.insets().safe_area.bottom)
    }
}

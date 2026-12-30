use std::rc::Rc;

use ferristube_innertube::Target;
use ferristube_ui::icons::Icon;
use ferristube_ui::rich_text::{OnOpen, rich_text};
use ferristube_ui::theme::Theme;
use gpui::prelude::*;
use gpui::{App, Context, FontWeight, Role, SharedString, Window, div, px};

use super::{PanelKind, Watch};

const SIDE: f32 = 16.0;

impl Watch {
    pub(super) fn opens_links(cx: &Context<Self>) -> OnOpen {
        let this = cx.weak_entity();
        Rc::new(move |target: &Target, _: &mut Window, cx: &mut App| {
            let _ = this.update(cx, |this, cx| this.follow(target, cx));
        })
    }

    pub(super) fn render_description(&self, window: &Window, cx: &Context<Self>) -> impl IntoElement + use<> {
        let page = div().id("description").size_full().overflow_y_scroll().restrict_scroll_to_axis();
        let Some(details) = &self.details else { return page };
        let theme = cx.global::<Theme>();
        let on_open = Self::opens_links(cx);
        let fact = |text: &Option<SharedString>, name: &'static str| {
            text.clone().map(|text| {
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .items_center()
                    .text_center()
                    .child(div().w_full().truncate().text_size(px(15.0)).font_weight(FontWeight::BOLD).child(text))
                    .child(div().text_size(px(12.0)).text_color(theme.text_secondary).child(name))
            })
        };
        let dislikes = self.dislikes.as_ref().map(|count| count.short.clone());
        let pressed = theme.chip_hover;
        let has_chapters = !details.chapters.is_empty();
        page.track_scroll(&details.description_scroll).child(
            div()
                .px(px(SIDE))
                .pb(window.insets().safe_area.bottom + px(SIDE))
                .flex()
                .flex_col()
                .gap_4()
                .child(
                    div()
                        .text_size(px(18.0))
                        .line_height(px(24.0))
                        .font_weight(FontWeight::BOLD)
                        .child(details.title.clone()),
                )
                .child(
                    div()
                        .text_size(px(14.0))
                        .line_height(px(20.0))
                        .text_color(theme.text_secondary)
                        .child(details.exact_line.clone()),
                )
                .child(
                    div()
                        .flex()
                        .gap_2()
                        .children(fact(&details.likes(), "Likes"))
                        .children(fact(&dislikes, "Dislikes")),
                )
                .when(!details.hashtags.text.is_empty(), |page| {
                    let tags = rich_text("hashtags".into(), &details.hashtags, on_open.clone());
                    page.child(div().text_size(px(14.0)).line_height(px(20.0)).child(tags))
                })
                .child(div().p_3().rounded(px(12.0)).bg(theme.chip).text_size(px(14.0)).line_height(px(20.0)).map(
                    |text| match details.description.text.is_empty() {
                        true => text.text_color(theme.text_secondary).child("There's no description."),
                        false => text.child(rich_text("description-text".into(), &details.description, on_open)),
                    },
                ))
                .when(has_chapters, |page| {
                    page.child(
                        div()
                            .id("open-chapters")
                            .role(Role::Button)
                            .aria_label("Chapters")
                            .h(px(48.0))
                            .px_3()
                            .flex()
                            .items_center()
                            .gap_3()
                            .rounded(px(12.0))
                            .bg(theme.chip)
                            .active(move |row| row.bg(pressed))
                            .on_click(cx.listener(|this, _, _, cx| this.show_panel(PanelKind::Chapters, cx)))
                            .child(Icon::ListView.view(24.0, theme.text))
                            .child(div().flex_1().text_size(px(15.0)).child("Chapters"))
                            .child(Icon::Forward.view(20.0, theme.text_secondary)),
                    )
                }),
        )
    }
}

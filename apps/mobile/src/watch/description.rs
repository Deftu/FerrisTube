use std::rc::Rc;

use ferristube_backend::{Word, word};
use ferristube_innertube::Target;
use ferristube_text as text;
use ferristube_tidy::Part;
use ferristube_ui::icons::Icon;
use ferristube_ui::rich_text::{OnOpen, rich_text};
use ferristube_ui::theme::Theme;
use gpui::prelude::*;
use gpui::{App, ClickEvent, Context, Div, FontWeight, Role, SharedString, Stateful, Window, div, px};

use super::{PanelKind, Watch};
use crate::letters::{Grows, are_large};
use crate::press::Touchable;
use crate::tools::hides;

pub const SIDE: f32 = 16.0;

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
        let fact = |text: &Option<SharedString>, name: SharedString| {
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
        let has_chapters = !details.chapters.is_empty();
        let has_transcript = self.transcript.params.is_some() && !hides(Part::Transcript, cx);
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
                        .children(fact(&details.likes(), word(Word::Likes, cx)))
                        .children(fact(&dislikes, text::watch::DISLIKES.get().into())),
                )
                // Above the text, whose end can be far away.
                .when(has_chapters || has_transcript, |page| {
                    let chapters = has_chapters.then(|| {
                        let open = cx.listener(|this, _: &ClickEvent, _, cx| this.show_panel(PanelKind::Chapters, cx));
                        way("open-chapters", Icon::ListView, word(Word::Chapters, cx), theme).on_click(open)
                    });
                    let transcript = has_transcript.then(|| {
                        let open = cx.listener(|this, _: &ClickEvent, _, cx| this.show_transcript(cx));
                        way("open-transcript", Icon::Captions, word(Word::Transcript, cx), theme).on_click(open)
                    });
                    page.child(
                        div()
                            .flex()
                            .when(are_large(), Styled::flex_col)
                            .gap_2()
                            .children(chapters)
                            .children(transcript),
                    )
                })
                .when(!details.hashtags.text.is_empty(), |page| {
                    let tags = rich_text("hashtags".into(), &details.hashtags, on_open.clone());
                    page.child(div().text_size(px(14.0)).line_height(px(20.0)).child(tags))
                })
                .child(div().p_3().rounded(px(12.0)).bg(theme.chip).text_size(px(14.0)).line_height(px(20.0)).map(
                    |text| match details.description.text.is_empty() {
                        true => text.text_color(theme.text_secondary).child(text::watch::NO_DESCRIPTION.get()),
                        false => {
                            text.child(rich_text("description-text".into(), &details.description, on_open.clone()))
                        }
                    },
                ))
                .child(div().pt_2().flex().flex_col().gap_6().children(self.render_sections(&on_open, cx))),
        )
    }
}

// To another panel.
fn way(id: &'static str, icon: Icon, name: impl Into<SharedString>, theme: &Theme) -> Stateful<Div> {
    let name = name.into();
    div()
        .id(id)
        .role(Role::Button)
        .aria_label(name.clone())
        .flex_1()
        .min_w_0()
        .tall(44.0)
        .px_3()
        .flex()
        .items_center()
        .gap_2()
        .rounded(px(12.0))
        .bg(theme.chip)
        .ripples(theme)
        .child(icon.view(22.0, theme.text))
        .child(div().truncate().text_size(px(14.0)).font_weight(FontWeight::MEDIUM).child(name))
}

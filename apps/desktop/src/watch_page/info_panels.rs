use ferristube_backend::{Word, word};
use ferristube_innertube::{InfoPanel, Making, RichText, Target};
use gpui::prelude::*;
use gpui::{App, Div, FontWeight, HighlightStyle, SharedString, StyledText, Window, div, px};

use super::shade::Shade;
use crate::fonts::Headline;
use crate::form::focusable;
use crate::icons::Icon;
use crate::rich_text::{OnOpen, rich_text};
use crate::theme::Theme;

// What YouTube adds below a video by itself.
pub struct InfoPanels {
    panels: Vec<Panel>,
    making: Option<Making>,
}

struct Panel {
    title: Option<SharedString>,
    // Begins with the source.
    text: SharedString,
    source_length: usize,
    note: RichText,
    url: Option<SharedString>,
    help: Option<SharedString>,
}

impl From<InfoPanel> for Panel {
    fn from(panel: InfoPanel) -> Self {
        let source = panel.source.map(|source| format!("{source} • ")).unwrap_or_default();
        Self {
            title: panel.title.map(Into::into),
            text: format!("{source}{}", panel.text.text).into(),
            source_length: source.len(),
            note: panel.note,
            url: panel.url.map(Into::into),
            help: panel.help.map(Into::into),
        }
    }
}

impl InfoPanels {
    pub fn new(panels: Vec<InfoPanel>, making: Option<Making>) -> Self {
        Self { panels: panels.into_iter().map(Into::into).collect(), making }
    }

    pub fn render(&self, shade: Shade, on_open: &OnOpen, cx: &App) -> impl Iterator<Item = Div> {
        let theme = cx.global::<Theme>();
        self.panels
            .iter()
            .enumerate()
            .map(move |(index, panel)| shade.flat(panel.view(index, on_open.clone(), theme, cx)))
    }

    // Goes into the open description.
    pub fn render_making(&self, on_open: OnOpen) -> Option<Div> {
        let making = self.making.as_ref()?;
        let title = making.title.clone().map(|title| div().font_weight(FontWeight::MEDIUM).child(title));
        let has_credit = !making.credit.text.is_empty();
        Some(
            div()
                .pt_6()
                .flex()
                .flex_col()
                .gap_2()
                .child(div().text_size(px(20.0)).line_height(px(28.0)).headline().child(making.heading.clone()))
                .child(div().children(title).child(rich_text("making".into(), &making.text, on_open.clone())))
                .when(has_credit, |view| view.child(rich_text("making-credit".into(), &making.credit, on_open))),
        )
    }
}

impl Panel {
    fn view(&self, index: usize, on_open: OnOpen, theme: &Theme, cx: &App) -> Div {
        let bold = HighlightStyle { font_weight: Some(FontWeight::MEDIUM), ..HighlightStyle::default() };
        let text = StyledText::new(self.text.clone());
        let text = if self.source_length > 0 { text.with_highlights([(0..self.source_length, bold)]) } else { text };
        let opens = |url: &SharedString| {
            let (target, on_open) = (Target::Web(url.to_string()), on_open.clone());
            move |_: &_, window: &mut Window, cx: &mut App| on_open(&target, window, cx)
        };
        let title = self.title.clone().map(|title| {
            div()
                .flex()
                .items_center()
                .gap_1()
                .text_size(px(16.0))
                .line_height(px(22.0))
                .font_weight(FontWeight::MEDIUM)
                .child(title)
                .when(self.url.is_some(), |title| title.child(Icon::External.view(16.0, theme.text)))
        });
        let body = div()
            .id(("info-panel", index))
            .flex()
            .flex_col()
            .gap_1()
            .children(title)
            .child(div().line_clamp(4).text_ellipsis().child(text))
            .when_some(self.url.as_ref(), |body, url| body.cursor_pointer().on_click(opens(url)));
        let help = self.help.as_ref().map(|url| {
            focusable(("info-panel-help", index), theme)
                .mx(px(-2.0))
                .text_size(px(12.0))
                .line_height(px(18.0))
                .text_color(theme.text_secondary)
                .hover(|style| style.underline())
                .child(word(Word::WhyThis, cx))
                .on_click(opens(url))
        });
        let has_note = !self.note.text.is_empty();
        div()
            .p_3()
            .flex()
            .gap_3()
            .rounded(px(12.0))
            .bg(theme.link.opacity(0.13))
            .text_size(px(14.0))
            .line_height(px(20.0))
            .child(Icon::Info.view(24.0, theme.text))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .items_start()
                    .gap_2()
                    .child(body)
                    .when(has_note, |view| {
                        let note = rich_text(("info-panel-note", index).into(), &self.note, on_open);
                        view.child(div().text_size(px(12.0)).line_height(px(18.0)).child(note))
                    })
                    .children(help),
            )
    }
}

use ferristube_backend::{Word, word};
use ferristube_innertube::InfoPanel;
use ferristube_ui::icons::Icon;
use ferristube_ui::theme::Theme;
use gpui::prelude::*;
use gpui::{Context, Div, FontWeight, HighlightStyle, Role, SharedString, StyledText, div, px};

use super::Watch;
use crate::destination::Destination;
use crate::press::Touchable;
use crate::top_bar::icon_button;

// All guessed.
const SIDE: f32 = 12.0;
const RADIUS: f32 = 12.0;

// What YouTube itself adds below a video, about its topic or whoever published it.
pub struct Note {
    title: Option<SharedString>,
    // Begins with whose words they are.
    text: SharedString,
    source_length: usize,
    more: SharedString,
    url: Option<String>,
    // Why YouTube shows it.
    help: Option<String>,
}

impl From<InfoPanel> for Note {
    fn from(panel: InfoPanel) -> Self {
        let source = panel.source.unwrap_or_default();
        let between = if source.is_empty() { "" } else { " · " };
        Self {
            title: panel.title.map(Into::into),
            source_length: source.len(),
            text: format!("{source}{between}{}", panel.text.text).into(),
            more: panel.note.text.into(),
            url: panel.url,
            help: panel.help,
        }
    }
}

impl Watch {
    pub(super) fn render_notes(&self, theme: &Theme, cx: &Context<Self>) -> impl Iterator<Item = Div> {
        self.notes.iter().enumerate().map(move |(index, note)| {
            let opens = |url: &String| {
                let to = Destination::at(url).unwrap_or_else(|| Destination::Outside(url.clone()));
                cx.listener(move |this, _, _, cx| this.go_to(to.clone(), cx))
            };
            let bold = HighlightStyle { font_weight: Some(FontWeight::MEDIUM), ..HighlightStyle::default() };
            let text = StyledText::new(note.text.clone());
            let text =
                if note.source_length > 0 { text.with_highlights([(0..note.source_length, bold)]) } else { text };
            let title = note.title.clone().map(|title| {
                div().text_size(px(14.0)).line_height(px(20.0)).font_weight(FontWeight::MEDIUM).child(title)
            });
            let more =
                (!note.more.is_empty()).then(|| div().pt_1().text_color(theme.text_secondary).child(note.more.clone()));
            let words = div()
                .id(("note", index))
                .flex_1()
                .min_w_0()
                .p(px(SIDE))
                .text_size(px(12.0))
                .line_height(px(16.0))
                .children(title)
                .child(div().line_clamp(3).text_ellipsis().child(text))
                .children(more)
                .when_some(note.url.as_ref(), |words, url| {
                    let name = note.title.clone().unwrap_or_else(|| note.text.clone());
                    words.role(Role::Link).aria_label(name).ripples(theme).on_click(opens(url))
                });
            let help = note.help.as_ref().map(|url| {
                icon_button("note-help", Icon::Info, word(Word::WhyThis, cx), 20.0, theme).on_click(opens(url))
            });
            let card = div().mx(px(SIDE)).flex().items_start().rounded(px(RADIUS)).overflow_hidden().bg(theme.chip);
            card.child(words).children(help)
        })
    }
}

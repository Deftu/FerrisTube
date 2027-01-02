use std::ops::Range;

use ferristube_backend::{Word, unless_offline, word};
use ferristube_text as text;
use ferristube_ui::TranscriptRow;
use ferristube_ui::text_input::{Edited, TextInput};
use ferristube_ui::theme::Theme;
use gpui::prelude::*;
use gpui::{
    AnyElement, Context, Entity, FontWeight, HighlightStyle, ListAlignment, ListState, Role, StyledText, Subscription,
    Task, Window, div, list, px,
};
use log::Level;

use super::panel::PanelKind;
use super::{Watch, WatchEvent};
use crate::field::{menu_area, search_input};
use crate::letters::{around, beside};
use crate::press::Touchable;
use crate::soon::{message, wide_button};

const OVERDRAW: f32 = 400.0;
const SIDE: f32 = 16.0;
const FIELD: f32 = 40.0;
const TIME: f32 = 56.0;

// What is said in the video.
pub struct Transcript {
    // For YouTube. Nothing if the video has none.
    pub params: Option<String>,
    state: State,
    field: Entity<TextInput>,
    // Each line that shows, with what was searched for in it.
    found: Vec<(usize, Option<Range<usize>>)>,
    lines: ListState,
    _edits: Subscription,
}

enum State {
    Waiting,
    Loading { _load: Task<()> },
    Failed,
    Ready(Vec<TranscriptRow>),
}

impl Transcript {
    pub fn new(cx: &mut Context<Watch>) -> Self {
        let field = search_input(word(Word::Search, cx), cx);
        let edits = cx.subscribe(&field, |this: &mut Watch, _, _: &Edited, cx| this.search_transcript(cx));
        Self {
            params: None,
            state: State::Waiting,
            field,
            found: Vec::new(),
            lines: ListState::new(0, ListAlignment::Top, px(OVERDRAW)),
            _edits: edits,
        }
    }

    // For another video.
    pub fn forget(&mut self) {
        self.params = None;
        self.state = State::Waiting;
        self.found.clear();
        self.lines.reset(0);
    }
}

impl Watch {
    pub(super) fn show_transcript(&mut self, cx: &mut Context<Self>) {
        self.show_panel(PanelKind::Transcript, cx);
        if matches!(self.transcript.state, State::Waiting | State::Failed) {
            self.load_transcript(cx);
        }
    }

    fn load_transcript(&mut self, cx: &mut Context<Self>) {
        let Some(params) = self.transcript.params.clone() else { return };
        self.transcript.field.update(cx, |field, cx| {
            field.set_placeholder(word(Word::Search, cx), cx);
            field.set_text("", cx);
        });
        let youtube = self.backend.youtube.clone();
        let lines = self.backend.run(async move { youtube.transcript(&params).await });
        let load = cx.spawn(async move |this, cx| {
            let lines = lines.await;
            let _ = this.update(cx, |this, cx| {
                this.transcript.state = match lines {
                    Ok(lines) => State::Ready(lines.into_iter().map(Into::into).collect()),
                    Err(error) => {
                        log::log!(unless_offline(&error, Level::Warn), "the transcript didn't load: {error:#}");
                        State::Failed
                    }
                };
                this.search_transcript(cx);
            });
        });
        self.transcript.state = State::Loading { _load: load };
        cx.notify();
    }

    fn search_transcript(&mut self, cx: &mut Context<Self>) {
        let words = self.transcript.field.read(cx).text().trim().to_lowercase();
        let Transcript { state: State::Ready(rows), found, lines, .. } = &mut self.transcript else { return };
        found.clear();
        found.extend(rows.iter().enumerate().filter_map(|(index, row)| Some((index, row.find(&words)?))));
        lines.reset(found.len());
        cx.notify();
    }

    fn render_transcript_line(&self, index: usize, cx: &Context<Self>) -> AnyElement {
        let theme = cx.global::<Theme>();
        let State::Ready(rows) = &self.transcript.state else { return div().into_any_element() };
        let line = self.transcript.found.get(index).and_then(|(row, part)| Some((rows.get(*row)?, part.clone())));
        let Some((row, part)) = line else { return div().into_any_element() };
        let start = row.start;
        let mark = HighlightStyle { font_weight: Some(FontWeight::BOLD), ..HighlightStyle::color(theme.link.into()) };
        let text = StyledText::new(row.text.clone()).with_highlights(part.map(|part| (part, mark)));
        div()
            .id(("line", index))
            .role(Role::Button)
            .aria_label(row.text.clone())
            .w_full()
            .px(px(SIDE))
            .py_2()
            .flex()
            .ripples(theme)
            .on_click(cx.listener(move |_, _, _, cx| cx.emit(WatchEvent::Seek(start))))
            .child(
                div()
                    .flex_none()
                    .w(px(beside(13.0, TIME)))
                    .text_size(px(13.0))
                    .text_color(theme.link)
                    .child(row.time.clone()),
            )
            .child(div().flex_1().min_w_0().text_size(px(14.0)).line_height(px(20.0)).child(text))
            .into_any_element()
    }

    pub(super) fn render_transcript(&self, window: &Window, cx: &Context<Self>) -> AnyElement {
        let theme = cx.global::<Theme>();
        match &self.transcript.state {
            State::Waiting | State::Loading { .. } => {
                return message(None, text::common::LOADING.get().into(), None, theme).into_any_element();
            }
            State::Failed => {
                let again = wide_button("transcript-again", text::common::TRY_AGAIN.get(), theme)
                    .on_click(cx.listener(|this, _, _, cx| this.load_transcript(cx)));
                return message(None, text::common::NOT_LOADED.get().into(), None, theme)
                    .child(again)
                    .into_any_element();
            }
            State::Ready(_) => {}
        }
        let field = div()
            .mx(px(SIDE))
            .mb_2()
            .h(px(around(FIELD, 16.0)))
            .px_4()
            .rounded_full()
            .bg(theme.chip)
            .text_size(px(16.0))
            .child(
                div()
                    .relative()
                    .size_full()
                    .child(self.transcript.field.clone())
                    .child(menu_area(self.transcript.field.clone())),
            );
        let body = if self.transcript.found.is_empty() {
            message(None, text::common::NOTHING_FOUND.get().into(), None, theme).into_any_element()
        } else {
            let lines = cx.processor(|this, index: usize, _, cx| this.render_transcript_line(index, cx));
            list(self.transcript.lines.clone(), lines).size_full().into_any_element()
        };
        div()
            .size_full()
            .pb(window.keyboard().bottom.max(window.insets().safe_area.bottom))
            .flex()
            .flex_col()
            .child(field)
            .child(div().flex_1().min_h_0().child(body))
            .into_any_element()
    }
}

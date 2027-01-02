use std::rc::Rc;

use ferristube_backend::{Word, word};
use ferristube_innertube::Target;
use ferristube_text as text;
use ferristube_ui::rich_text::{OnOpen, rich_text};
use ferristube_ui::short::Texts;
use ferristube_ui::theme::Theme;
use gpui::prelude::*;
use gpui::{AnyElement, App, Context, Div, FontWeight, ScrollHandle, SharedString, Window, div, px, relative};

use super::ShortsPage;
use crate::piece::filled;
use crate::slide_up::{SlideUp, is_up};
use crate::soon::message;

// Guessed: how much of the page a sheet takes.
pub const SHEET: f32 = 0.66;
const SIDE: f32 = 16.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Panel {
    Comments,
    Description,
}

// The sheet over the lower part, while the Short goes on above it.
pub struct PanelState {
    pub kind: Panel,
    pub sheet: SlideUp,
    // Whose comments are in it.
    filled_for: Option<SharedString>,
    scroll: ScrollHandle,
}

impl PanelState {
    pub fn new() -> Self {
        Self { kind: Panel::Comments, sheet: SlideUp::new(), filled_for: None, scroll: ScrollHandle::new() }
    }

    pub fn covers(&self) -> f32 {
        self.sheet.shown()
    }
}

impl ShortsPage {
    pub(super) fn open_panel(&mut self, kind: Panel, cx: &mut Context<Self>) {
        self.panel.kind = kind;
        self.panel.scroll = ScrollHandle::new();
        self.panel.sheet.open(cx);
        self.fill_panel(cx);
        cx.notify();
    }

    pub(super) fn close_panel(&mut self, cx: &mut Context<Self>) {
        self.panel.sheet.close(cx);
        cx.notify();
    }

    // What is in it comes with the Short's details.
    pub(super) fn fill_panel(&mut self, cx: &mut Context<Self>) {
        if !self.panel.sheet.is_open() || self.panel.kind != Panel::Comments {
            return;
        }
        let Some(short) = self.current().map(|short| short.read(cx)) else { return };
        let Some(about) = short.about.as_ref().filter(|_| self.panel.filled_for.as_ref() != Some(&short.id)) else {
            return;
        };
        let (id, token) = (short.id.clone(), about.texts.comments.clone());
        self.panel.filled_for = Some(id.clone());
        self.comments.update(cx, |comments, cx| comments.open(id, token, None, cx));
    }

    // One step: from the replies to the comments, and then out. Returns whether there was one.
    pub(super) fn leave_panel(&mut self, cx: &mut Context<Self>) -> bool {
        if !self.panel.sheet.is_open() {
            return false;
        }
        self.panel.sheet.lean(0.0);
        let has_replies = self.panel.kind == Panel::Comments && self.comments.read(cx).has_replies_open();
        if has_replies {
            self.comments.update(cx, |comments, cx| comments.close_replies(cx));
        } else {
            self.panel.sheet.close(cx);
        }
        cx.notify();
        true
    }

    fn render_description(&self, texts: &Texts, cx: &Context<Self>) -> impl IntoElement + use<> {
        let theme = cx.global::<Theme>();
        let this = cx.weak_entity();
        let on_open: OnOpen = Rc::new(move |target: &Target, _: &mut Window, cx: &mut App| {
            let _ = this.update(cx, |this, cx| this.follow(target, cx));
        });
        let facts = texts.facts.iter().map(|fact| {
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .items_center()
                .text_center()
                .child(
                    div()
                        .w_full()
                        .truncate()
                        .text_size(px(15.0))
                        .font_weight(FontWeight::BOLD)
                        .child(fact.value.clone()),
                )
                .child(div().text_size(px(12.0)).text_color(theme.text_secondary).child(fact.label.clone()))
        });
        let title = rich_text("short-title".into(), &texts.title, on_open.clone());
        div()
            .id("short-description")
            .size_full()
            .overflow_y_scroll()
            .restrict_scroll_to_axis()
            .track_scroll(&self.panel.scroll)
            .child(
                div()
                    .px(px(SIDE))
                    .pb(px(SIDE))
                    .flex()
                    .flex_col()
                    .gap_4()
                    .text_size(px(14.0))
                    .line_height(px(20.0))
                    .child(div().text_size(px(16.0)).line_height(px(22.0)).font_weight(FontWeight::MEDIUM).child(title))
                    .child(div().flex().gap_2().children(facts))
                    .when(!texts.description.text.is_empty(), |about| {
                        let text = rich_text("short-text".into(), &texts.description, on_open);
                        about.child(div().p_3().rounded(px(12.0)).bg(theme.chip).child(text))
                    }),
            )
    }

    pub(super) fn render_panel(&self, window: &Window, cx: &Context<Self>) -> Option<Div> {
        // The page is drawn for every step of a swipe.
        if !self.panel.sheet.is_there() {
            return None;
        }
        let texts = self.current().and_then(|short| short.read(cx).about.as_ref()).map(|about| about.texts.clone());
        let is_replies = self.panel.kind == Panel::Comments && self.comments.read(cx).has_replies_open();
        let (title, body): (SharedString, AnyElement) = match (self.panel.kind, &texts) {
            (_, None) => (
                SharedString::default(),
                message(None, text::common::LOADING.get().into(), None, cx.global()).into_any_element(),
            ),
            (Panel::Description, Some(texts)) => {
                (word(Word::AboutShort, cx), self.render_description(texts, cx).into_any_element())
            }
            (Panel::Comments, Some(_)) => {
                let title = if is_replies { text::comments::REPLIES.get().into() } else { word(Word::Comments, cx) };
                (title, filled(&self.comments).into_any_element())
            }
        };
        let back = is_replies.then_some(
            (|this: &mut Self, cx: &mut Context<Self>| {
                this.leave_panel(cx);
            }) as fn(&mut Self, &mut Context<Self>),
        );
        let (comments, scroll) = (self.comments.clone(), is_up(&self.panel.scroll));
        let is_description = self.panel.kind == Panel::Description;
        let is_at_top = move |cx: &App| if is_description { scroll(cx) } else { comments.read(cx).is_at_top() };
        let of: fn(&mut Self) -> &mut SlideUp = |this| &mut this.panel.sheet;
        let sheet = self.panel.sheet.view_with(title, back, body, Rc::new(is_at_top), of, window, cx)?;
        let theme = cx.global::<Theme>();
        Some(div().absolute().left_0().bottom_0().w_full().h(relative(SHEET)).text_color(theme.text).child(sheet))
    }
}

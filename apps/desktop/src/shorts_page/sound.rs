use anyhow::Result;
use ferristube_innertube::Feed;
use ferristube_ui::short::Texts;
use gpui::prelude::*;
use gpui::{Context, Div, EventEmitter, FontWeight, SharedString, Task, Window, canvas, div, px};
use log::Level;

use crate::backend::{Backend, unless_offline};
use crate::card_margin::Margin;
use crate::cards::{CardView, failure, grid_card, spinner};
use crate::navigation::PageEvent;
use crate::streamer::{channel_label, without_handles};
use crate::theme::Theme;

const COLUMNS: f32 = 2.0;
const GAP: f32 = 12.0;

// Other Shorts with the same sound.
pub struct SoundView {
    backend: Backend,
    name: SharedString,
    owner: Option<SharedString>,
    cards: Vec<CardView>,
    next: Option<String>,
    has_failed: bool,
    load: Option<Task<()>>,
    pub width: f32,
}

impl EventEmitter<PageEvent> for SoundView {}

impl SoundView {
    pub fn new(cx: &mut Context<Self>) -> Self {
        Self {
            backend: cx.global::<Backend>().clone(),
            name: SharedString::default(),
            owner: None,
            cards: Vec::new(),
            next: None,
            has_failed: false,
            load: None,
            width: 0.0,
        }
    }

    pub fn open(&mut self, texts: Option<&Texts>, cx: &mut Context<Self>) {
        let sound = texts.and_then(|texts| texts.sound.as_ref());
        self.name = sound.map(|sound| sound.name.clone()).unwrap_or_default();
        self.owner = sound.and_then(|sound| sound.owner.clone());
        self.next = sound.and_then(|sound| sound.shorts.clone());
        self.cards.clear();
        self.has_failed = false;
        self.load = None;
        cx.notify();
    }

    fn load_more(&mut self, cx: &mut Context<Self>) {
        if self.load.is_some() {
            return;
        }
        let Some(token) = self.next.clone() else { return };
        self.has_failed = false;
        let youtube = self.backend.youtube.clone();
        let feed = self.backend.run(async move { youtube.more_feed(&token).await });
        self.load = Some(cx.spawn(async move |this, cx| {
            let feed = feed.await;
            let _ = this.update(cx, |this, cx| this.receive(feed, cx));
        }));
        cx.notify();
    }

    fn receive(&mut self, feed: Result<Feed>, cx: &mut Context<Self>) {
        self.load = None;
        match feed {
            Ok(feed) => {
                let cards = feed.sections.into_iter().flat_map(|section| section.cards).map(CardView::public);
                let count = self.cards.len();
                self.cards.extend(cards.filter(CardView::is_short));
                // A page without anything that still points to another one would load forever.
                self.next = feed.next.filter(|_| self.cards.len() > count);
            }
            Err(error) => {
                log::log!(unless_offline(&error, Level::Error), "the Shorts with this sound didn't load: {error:#}");
                self.has_failed = true;
            }
        }
        cx.notify();
    }

    fn render_end(&self, theme: &Theme, cx: &Context<Self>) -> Option<Div> {
        let end = div().w_full().h(px(72.0)).flex().items_center().justify_center();
        if self.has_failed {
            return Some(end.child(failure("These Shorts didn't load.", theme, cx, Self::load_more)));
        }
        if self.load.is_some() {
            return Some(end.child(spinner(theme)));
        }
        self.next.as_ref()?;
        let this = cx.weak_entity();
        Some(end.child(canvas(
            move |bounds, window, cx| {
                let visible = window.content_mask().bounds;
                if bounds.top() < visible.bottom() + visible.size.height {
                    window.defer(cx, move |_, cx| {
                        let _ = this.update(cx, |this, cx| this.load_more(cx));
                    });
                }
            },
            |_, _, _, _| {},
        )))
    }
}

impl Render for SoundView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.global::<Theme>();
        let width = ((self.width - GAP * (COLUMNS - 1.0)) / COLUMNS).floor().max(1.0);
        let owner = self.owner.as_ref().map(|owner| channel_label(owner, None, cx));
        let cards = self.cards.iter().enumerate();
        div()
            .flex()
            .flex_col()
            .gap_4()
            .child(
                div()
                    .child(
                        div()
                            .text_size(px(16.0))
                            .font_weight(FontWeight::MEDIUM)
                            .child(without_handles(&self.name, cx)),
                    )
                    .children(owner.map(|owner| {
                        div().text_size(px(14.0)).line_height(px(20.0)).text_color(theme.text_secondary).child(owner)
                    })),
            )
            .child(div().flex().flex_wrap().gap_x(px(GAP)).gap_y_4().children(
                cards.map(|(index, card)| {
                    grid_card(("sound-short", index), card, width, Margin::in_grid(GAP), theme, cx)
                }),
            ))
            .children(self.render_end(theme, cx))
    }
}

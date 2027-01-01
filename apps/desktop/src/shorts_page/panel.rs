use ferristube_backend::{Word, word};
use ferristube_innertube::Target;
use ferristube_ui::short::Texts;
use gpui::prelude::*;
use gpui::{
    AnyElement, ClickEvent, Context, Div, FontWeight, Pixels, Point, ScrollHandle, SharedString, Window, div, point, px,
};
use std::rc::Rc;

use super::layout::PanelStyle;
use super::{Layout, ShortsPage};
use crate::autoscroll::Scroller;
use crate::cards::{hides_counts, spinner};
use crate::fonts::Headline;
use crate::icons::Icon;
use crate::motion::{Look, Presence};
use crate::navigation::PageEvent;
use crate::rich_text::{OnMenu, OnOpen, link_menu, rich_text};
use crate::scrollbar::scrollbar;
use crate::streamer::small_cover;
use crate::theme::Theme;
use crate::tooltip::tooltip;

const PADDING: f32 = 16.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Panel {
    Comments,
    Description,
    Sound,
}

// What the panel beside the player shows, and for which Short.
pub struct PanelState {
    kind: Panel,
    pub(super) filled_for: Option<String>,
    texts: Option<Rc<Texts>>,
    pub presence: Presence,
    scroll: ScrollHandle,
}

impl Default for PanelState {
    fn default() -> Self {
        Self {
            kind: Panel::Comments,
            filled_for: None,
            texts: None,
            presence: Presence::panel(),
            scroll: ScrollHandle::new(),
        }
    }
}

impl ShortsPage {
    pub(super) fn toggle_panel(&mut self, kind: Panel, cx: &mut Context<Self>) {
        let is_open = self.panel.presence.is_shown() && self.panel.kind == kind;
        if self.panel.kind != kind {
            self.panel.filled_for = None;
        }
        self.panel.kind = kind;
        self.panel.presence.set(!is_open);
        self.fill_panel(cx);
        cx.notify();
    }

    pub(super) fn close_panel(&mut self, cx: &mut Context<Self>) -> bool {
        let was_open = self.panel.presence.is_shown();
        if was_open {
            self.panel.presence.set(false);
            cx.notify();
        }
        was_open
    }

    // An open panel goes along to the next Short, once its details are there.
    pub(super) fn fill_panel(&mut self, cx: &mut Context<Self>) {
        if !self.panel.presence.is_shown() {
            return;
        }
        let Some(short) = self.current().map(|short| short.read(cx)) else { return };
        let video_id = &short.link.video_id;
        if self.panel.filled_for.as_ref() == Some(video_id) {
            return;
        }
        let texts = short.about.as_ref().map(|about| about.texts.clone());
        self.panel.filled_for = texts.is_some().then(|| video_id.clone());
        if self.panel.kind == Panel::Sound && texts.as_ref().is_some_and(|texts| texts.sound.is_none()) {
            self.panel.presence.set(false);
            return;
        }
        self.panel.scroll.set_offset(point(px(0.0), px(0.0)));
        match self.panel.kind {
            Panel::Comments => {
                let token = texts.as_ref().and_then(|texts| texts.comments.clone());
                self.comments.update(cx, |comments, cx| comments.open(token, cx));
            }
            Panel::Sound => self.sound.update(cx, |sound, cx| sound.open(texts.as_deref(), cx)),
            Panel::Description => {}
        }
        self.panel.texts = texts;
    }

    pub(super) fn forget_panel(&mut self, cx: &mut Context<Self>) {
        self.panel = PanelState::default();
        self.comments.update(cx, |comments, cx| comments.open(None, cx));
        self.sound.update(cx, |sound, cx| sound.open(None, cx));
    }

    fn render_description(texts: &Texts, cx: &Context<Self>) -> Div {
        let theme = cx.global::<Theme>();
        let on_open: OnOpen = Rc::new(cx.listener(|this, target: &Target, _, cx| {
            if let Some(short) = this.current().cloned() {
                short.update(cx, |short, cx| short.follow(target, cx));
            }
        }));
        let this = cx.weak_entity();
        let on_menu: OnMenu = Rc::new(move |target: &Target, position: Point<Pixels>, _: &mut Window, cx| {
            let _ = this.update(cx, |_, cx| cx.emit(PageEvent::Menu(link_menu(target, position))));
        });
        let has_no_counts = hides_counts(cx);
        let facts = texts.facts.iter().filter(|fact| !(fact.is_count && has_no_counts)).map(|fact| {
            div()
                .flex()
                .flex_col()
                .items_center()
                .child(
                    div()
                        .text_size(px(16.0))
                        .line_height(px(22.0))
                        .font_weight(FontWeight::MEDIUM)
                        .child(fact.value.clone()),
                )
                .child(
                    div()
                        .text_size(px(12.0))
                        .line_height(px(18.0))
                        .text_color(theme.text_secondary)
                        .child(fact.label.clone()),
                )
        });
        div()
            .flex()
            .flex_col()
            .gap_4()
            .text_size(px(14.0))
            .line_height(px(20.0))
            .child(
                div()
                    .text_size(px(16.0))
                    .line_height(px(22.0))
                    .font_weight(FontWeight::MEDIUM)
                    .child(rich_text("short-title".into(), &texts.title, on_open.clone()).on_menu(on_menu.clone())),
            )
            .child(div().flex().justify_around().gap_4().children(facts))
            .when(!texts.description.text.is_empty(), |about| {
                about.child(
                    div()
                        .p_3()
                        .rounded(px(12.0))
                        .bg(theme.chip)
                        .child(rich_text("short-text".into(), &texts.description, on_open).on_menu(on_menu)),
                )
            })
    }

    pub(super) fn render_panel(&self, look: Look, layout: &Layout, cx: &mut Context<Self>) -> Div {
        let theme = cx.global::<Theme>().clone();
        // Comments leave room above their own header.
        let room_above = if self.panel.kind == Panel::Comments { 24.0 } else { 0.0 };
        let content = match (&self.panel.texts, self.panel.kind) {
            (None, _) => div().flex().justify_center().py_6().child(spinner(&theme)).into_any_element(),
            (Some(_), Panel::Comments) => self.comments.clone().into_any_element(),
            (Some(_), Panel::Description) if self.is_title_covered(cx) => {
                let text = "Streamer mode is on, so the title and description are covered.";
                let on_show = cx.listener(|this, _: &ClickEvent, _, cx| {
                    if let Some(short) = this.current().cloned() {
                        short.update(cx, |short, cx| short.uncover_title(cx));
                    }
                });
                small_cover("show-description", text, &theme, on_show).into_any_element()
            }
            (Some(texts), Panel::Description) => Self::render_description(texts, cx).into_any_element(),
            (Some(_), Panel::Sound) => {
                self.sound.update(cx, |sound, _| sound.width = layout.panel_width - 2.0 * PADDING - 2.0);
                self.sound.clone().into_any_element()
            }
        };
        let title: SharedString = match self.panel.kind {
            // They have a title of their own, with their number.
            Panel::Comments => SharedString::default(),
            Panel::Description => word(Word::AboutShort, cx),
            Panel::Sound => "Sound".into(),
        };
        let hover = theme.chip_hover;
        let header = div()
            .h(px(56.0))
            .px(px(PADDING))
            .flex()
            .flex_none()
            .items_center()
            .justify_between()
            .child(div().text_size(px(20.0)).headline().child(title))
            .child(
                div()
                    .id("close-panel")
                    .size(px(40.0))
                    .mr(px(-8.0))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded_full()
                    .cursor_pointer()
                    .hover(move |style| style.bg(hover))
                    .tooltip(tooltip(word(Word::Close, cx)))
                    .child(Icon::Close.view(24.0, theme.text))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.close_panel(cx);
                    })),
            );
        let body = |content: AnyElement| {
            div()
                .id("panel-body")
                .size_full()
                .overflow_y_scroll()
                .track_scroll(&self.panel.scroll)
                .child(div().px(px(PADDING)).pb_4().mt(px(-room_above)).child(content))
        };
        let is_sheet = layout.panel == PanelStyle::Sheet;
        let below = (1.0 - look.value) * if is_sheet { layout.panel_height } else { PADDING };
        div()
            .absolute()
            .top(px(layout.panel_top + below))
            .left(px(layout.panel_left()))
            .w(px(layout.panel_width))
            .h(px(layout.panel_height))
            .flex()
            .flex_col()
            .occlude()
            .text_area("panel")
            .on_scroll(|_, _, cx| cx.stop_propagation())
            .bg(theme.background)
            .map(|panel| match layout.panel {
                PanelStyle::Card => {
                    panel.bg(theme.page()).rounded(px(12.0)).border_1().border_color(theme.outline).opacity(look.value)
                }
                PanelStyle::Sheet => panel.rounded_t(px(12.0)),
                PanelStyle::Column => panel.opacity(look.value),
            })
            .child(header)
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .child(body(content))
                    .child(scrollbar(&Scroller::Page(self.panel.scroll.clone()))),
            )
    }
}

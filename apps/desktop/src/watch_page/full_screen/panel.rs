use ferristube_backend::{Word, word};
use gpui::prelude::*;
use gpui::{AnyElement, Context, Div, KeyDownEvent, Stateful, StyleRefinement, Window, div, point, px};

use super::super::WatchPage;
use super::super::saved::Origin;
use super::super::shade::Shade;
use super::Offer;
use crate::autoscroll::Scroller;
use crate::fonts::Headline;
use crate::form::focusable;
use crate::icons::Icon;
use crate::motion::Look;
use crate::scrollbar::scrollbar;
use crate::theme::Theme;
use crate::tooltip::tooltip;

pub(super) const WIDTH: f32 = 402.0;
const HEADER: f32 = 56.0;
const PADDING: f32 = 16.0;

// Beside the video, which gets smaller for it.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Panel {
    Description,
    Comments,
    Chat,
    Cards,
    // The queue and the playlist.
    Lists,
    Extensions,
}

impl WatchPage {
    pub(in crate::watch_page) fn toggle_panel(&mut self, panel: Panel, cx: &mut Context<Self>) {
        let full_screen = &mut self.full_screen;
        if full_screen.presence.is_shown() && full_screen.panel == Some(panel) {
            self.close_panel(cx);
            return;
        }
        full_screen.panel = Some(panel);
        full_screen.presence.set(true);
        full_screen.panel_scroll.set_offset(point(px(0.0), px(0.0)));
        if panel == Panel::Chat {
            self.chat.update(cx, |chat, cx| chat.show(cx));
        }
        cx.notify();
    }

    pub(super) fn close_panel(&mut self, cx: &mut Context<Self>) {
        self.full_screen.presence.set(false);
        cx.notify();
    }

    // Nothing for one that the user hides meanwhile, or that this video doesn't have.
    pub(super) fn shown_panel(&mut self, offer: Offer, cx: &mut Context<Self>) -> Option<(Panel, Look)> {
        let panel = self.full_screen.panel?;
        let is_offered = match panel {
            Panel::Description => self.details.is_some(),
            Panel::Comments => offer.has_comments,
            Panel::Chat => offer.has_chat,
            Panel::Cards => self.cards.are_on_player(cx),
            Panel::Lists => self.has_lists(cx),
            Panel::Extensions => offer.has_extensions,
        };
        // Its own button hides the chat for good, which is only meant for the panel here.
        let is_closed = panel == Panel::Chat && self.chat.read(cx).is_hidden();
        if is_closed && self.full_screen.presence.is_shown() {
            self.full_screen.presence.set(false);
            self.chat.update(cx, |chat, cx| chat.show(cx));
        }
        let look = self.full_screen.presence.look(cx).filter(|_| is_offered);
        if look.is_none() {
            self.full_screen.panel = None;
            self.full_screen.presence.set(false);
        }
        look.map(|look| (panel, look))
    }

    pub(super) fn render_panel(&self, panel: Panel, height: f32, window: &Window, cx: &mut Context<Self>) -> Div {
        let theme = cx.global::<Theme>().clone();
        let frame = div()
            .w(px(WIDTH))
            .h_full()
            .flex()
            .flex_col()
            .text_area("full-screen-panel")
            .when(matches!(panel, Panel::Cards | Panel::Lists), |frame| {
                // With the keys on something in it, Escape would only leave that.
                frame.on_key_down(cx.listener(|this, event: &KeyDownEvent, _, cx| {
                    if event.keystroke.key == "escape" {
                        this.close_panel(cx);
                        cx.stop_propagation();
                    }
                }))
            })
            .bg(theme.background)
            .text_color(theme.text);
        let (title, body) = match panel {
            Panel::Chat => {
                self.chat.update(cx, |chat, _| (chat.height, chat.width) = (height, WIDTH));
                return frame.child(self.chat.clone().cached(StyleRefinement::default().size_full()));
            }
            Panel::Lists => return frame.child(self.render_lists(height, window, cx)),
            Panel::Description if self.side.read(cx).is_open() => {
                self.side.update(cx, |side, _| side.height = height);
                return frame.child(self.side.clone());
            }
            Panel::Cards => {
                let rows = div().pt_4().flex().flex_col().gap_4().children(self.cards.rows(&theme, cx));
                (self.cards.title().cloned().unwrap_or_default(), rows.into_any_element())
            }
            Panel::Extensions => {
                ("Extensions".into(), div().pt_4().child(self.extension_cards.clone()).into_any_element())
            }
            Panel::Description => (word(Word::Description, cx), self.render_about(&theme, window, cx)),
            Panel::Comments => (word(Word::Comments, cx), self.comments.clone().into_any_element()),
        };
        let scroll = &self.full_screen.panel_scroll;
        let header = div()
            .h(px(HEADER))
            .flex_none()
            .flex()
            .items_center()
            .justify_between()
            .pl(px(PADDING))
            .pr_2()
            .border_b_1()
            .border_color(theme.outline)
            .child(div().text_size(px(20.0)).flex_1().min_w_0().truncate().headline().child(title))
            .child(self.render_close_button(&theme, cx));
        let body = div()
            .id("full-screen-panel-body")
            .size_full()
            .overflow_y_scroll()
            .restrict_scroll_to_axis()
            .track_scroll(scroll)
            .child(div().selectable(true).px(px(PADDING)).pb(px(PADDING)).child(body));
        let bar = scrollbar(&Scroller::Page(scroll.clone()));
        frame.child(header).child(div().relative().flex_1().min_h_0().child(body).child(bar))
    }

    pub(super) fn render_close_button(&self, theme: &Theme, cx: &Context<Self>) -> Stateful<Div> {
        let hover = theme.chip;
        focusable("close-full-screen-panel", theme)
            .when_some(self.full_screen.close.as_ref(), |button, focus| button.track_focus(focus))
            .size(px(40.0))
            .flex()
            .items_center()
            .justify_center()
            .rounded_full()
            .hover(move |style| style.bg(hover))
            .tooltip(tooltip(word(Word::Close, cx)))
            .child(Icon::Close.view(24.0, theme.text))
            .on_click(cx.listener(|this, _, _, cx| this.close_panel(cx)))
    }

    fn render_about(&self, theme: &Theme, window: &Window, cx: &Context<Self>) -> AnyElement {
        let Some(details) = &self.details else { return div().into_any_element() };
        let width = WIDTH - 2.0 * PADDING;
        let shade = Shade(None);
        div()
            .pt_4()
            .flex()
            .flex_col()
            .gap_3()
            .child(div().text_size(px(20.0)).line_height(px(28.0)).headline().child(self.shown_title(details, cx)))
            .children(self.render_source(theme, cx))
            .child(self.render_channel(details, theme, cx))
            .children(details.info_panels.render(shade, &self.opens_links(cx), cx))
            .children(self.render_description(details, width, window, cx))
            .when(self.origin == Origin::YouTube && !self.is_title_covered(cx), |about| {
                about.child(self.context.clone())
            })
            .into_any_element()
    }
}

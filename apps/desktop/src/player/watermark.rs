use std::time::Duration;

use ferristube_backend::{Word, word};
use ferristube_innertube::Watermark;
use ferristube_player::Phase;
use ferristube_tidy::Part;
use gpui::prelude::*;
use gpui::{
    App, Context, Div, FontWeight, ImageSource, MouseButton, ObjectFit, SharedString, Stateful, Window, div, img, px,
    rgb, rgba,
};

use super::end_screen::Subscribe;
use super::layout::Layout;
use super::view::{PlayerView, Shape, Stage};
use crate::extensions::hides;
use crate::motion::Presence;
use crate::navigation::{PageEvent, Place};
use crate::streamer::is_hidden_channel;
use crate::theme::white;

const SIZE: f32 = 40.0;
const DIM: f32 = 0.7;
const GAP: f32 = 10.0;
const BOTTOM: f32 = 24.0;
// More room for the buttons that full screen has there.
const OVER_BUTTONS: f32 = 51.0;
const PANEL: f32 = 246.0;
const NAME: f32 = 215.0;
const PANEL_COLOUR: u32 = 0x1c1c1ce6;
const APPEAR_TIME: Duration = Duration::from_millis(250);
const VANISH_TIME: Duration = Duration::from_millis(100);

// The channel's own small picture over its video.
pub struct Mark {
    watermark: Watermark,
    image: ImageSource,
    name: SharedString,
    channel: SharedString,
    shown: Presence,
    panel: Presence,
    is_hovered: bool,
}

impl From<Watermark> for Mark {
    fn from(watermark: Watermark) -> Self {
        let presence = Presence::hidden().lasting(APPEAR_TIME, VANISH_TIME);
        Self {
            image: watermark.image.clone().into(),
            name: watermark.name.clone().into(),
            channel: watermark.channel.clone().into(),
            watermark,
            shown: presence,
            panel: presence,
            is_hovered: false,
        }
    }
}

impl PlayerView {
    pub(super) fn is_watermark_due(&self, cx: &App) -> bool {
        let Some(mark) = &self.watermark else { return false };
        let is_possible = self.shape == Shape::Page && matches!(self.stage, Stage::Video) && self.prompt().is_none();
        if !is_possible || hides(Part::Watermark, cx) {
            return false;
        }
        self.status().is_some_and(|status| {
            let is_playable = status.phase != Phase::Ended && status.error.is_none();
            is_playable && (mark.watermark.start..mark.watermark.end).contains(&status.position)
        })
    }

    pub(super) fn show_watermark_subscription(&mut self, channel: &str, is_subscribed: bool) {
        if let Some(mark) = self.watermark.as_mut().filter(|mark| mark.channel == channel) {
            mark.watermark.is_subscribed = is_subscribed;
        }
    }

    pub(super) fn animate_watermark(&mut self, cx: &App) {
        let is_due = self.is_watermark_due(cx);
        if let Some(mark) = &mut self.watermark {
            mark.is_hovered &= is_due;
            mark.shown.set(is_due);
            mark.panel.set(mark.is_hovered);
        }
    }

    pub(super) fn render_watermark(
        &self,
        layout: &Layout,
        window: &Window,
        cx: &Context<Self>,
    ) -> Option<Stateful<Div>> {
        let mark = self.watermark.as_ref().filter(|mark| !is_hidden_channel(Some(&mark.channel), cx))?;
        let look = mark.shown.look(cx)?;
        look.follow(window);
        let channel = mark.channel.clone();
        let picture = div()
            .id("watermark-picture")
            .flex_none()
            .opacity(if mark.is_hovered { 1.0 } else { DIM })
            .cursor_pointer()
            .child(img(mark.image.clone()).size(px(SIZE)).object_fit(ObjectFit::Contain))
            .on_click(cx.listener(move |_, _, _, cx| {
                cx.stop_propagation();
                cx.emit(PageEvent::Go(Place::channel(channel.as_ref())));
            }));
        Some(
            div()
                .id("watermark")
                .absolute()
                .right(px(layout.side))
                .bottom(px(BOTTOM + layout.bar * self.controls.value() + self.above_buttons(OVER_BUTTONS)))
                .opacity(look.value)
                .flex()
                .items_end()
                .gap(px(GAP))
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_click(|_, _, cx| cx.stop_propagation())
                .on_hover(cx.listener(|this, is_hovered: &bool, _, cx| {
                    if let Some(mark) = &mut this.watermark {
                        mark.is_hovered = *is_hovered;
                    }
                    cx.notify();
                }))
                .children(mark.panel.look(cx).map(|look| {
                    look.follow(window);
                    Self::render_channel_panel(mark, cx).opacity(look.value)
                }))
                .child(picture),
        )
    }

    fn render_channel_panel(mark: &Mark, cx: &Context<Self>) -> Div {
        let (channel, is_subscribed) = (mark.channel.clone(), mark.watermark.is_subscribed);
        let subscribe = mark.watermark.can_subscribe.then(|| {
            div().px(px(10.0)).pb(px(10.0)).flex().child(
                div()
                    .id("watermark-subscribe")
                    .h(px(28.0))
                    .px_3()
                    .flex()
                    .items_center()
                    .rounded_full()
                    .text_size(px(12.0))
                    .font_weight(FontWeight::MEDIUM)
                    .cursor_pointer()
                    .when(is_subscribed, |button| button.bg(white(0.1)).hover(|style| style.bg(white(0.2))))
                    .when(!is_subscribed, |button| {
                        button.bg(white(1.0)).text_color(rgb(0x0f0f0f)).hover(|style| style.bg(white(0.9)))
                    })
                    .child(word(if is_subscribed { Word::Subscribed } else { Word::Subscribe }, cx))
                    .on_click(cx.listener(move |_, _, _, cx| {
                        cx.stop_propagation();
                        cx.emit(Subscribe { channel: channel.clone(), is_wanted: !is_subscribed });
                    })),
            )
        });
        div()
            .max_w(px(PANEL))
            .rounded(px(8.0))
            .bg(rgba(PANEL_COLOUR))
            .text_color(rgb(0xeeeeee))
            .text_size(px(13.0))
            .child(div().max_w(px(NAME)).px(px(10.0)).pt(px(10.0)).pb(px(8.0)).truncate().child(mark.name.clone()))
            .children(subscribe)
    }
}

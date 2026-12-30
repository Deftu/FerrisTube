use std::time::Duration;

use ferristube_innertube::PaidPromotion;
use ferristube_player::Phase;
use gpui::prelude::*;
use gpui::{Context, Div, FontWeight, MouseButton, SharedString, Stateful, Window, div, px};

use super::layout::Layout;
use super::view::{PlayerView, Stage};
use crate::browser::open_in_browser;
use crate::motion::Presence;
use crate::theme::{black, white};

const TOP: f32 = 8.0;
const UNDER_TITLE: f32 = 48.0;
const APPEAR_TIME: Duration = Duration::from_millis(250);
const VANISH_TIME: Duration = Duration::from_millis(100);
const GROUP: &str = "paid-promotion";

pub struct Promotion {
    text: SharedString,
    help: Option<SharedString>,
    start: f64,
    end: f64,
    shown: Presence,
}

impl Promotion {
    // It shows from where the video starts, also when that's in the middle.
    pub fn new(promotion: &PaidPromotion, start: f64) -> Self {
        Self {
            text: promotion.text.clone().into(),
            help: promotion.help.clone().map(Into::into),
            start,
            end: start + promotion.time,
            shown: Presence::hidden().lasting(APPEAR_TIME, VANISH_TIME),
        }
    }
}

impl PlayerView {
    pub(super) fn is_promotion_due(&self) -> bool {
        let Some(promotion) = &self.promotion else { return false };
        // The small player's buttons are in the same corner.
        if !matches!(self.stage, Stage::Video) || (self.is_small() && self.are_controls_visible()) {
            return false;
        }
        self.status().is_some_and(|status| {
            let is_playable = status.phase != Phase::Ended && status.error.is_none();
            is_playable && (promotion.start..promotion.end).contains(&status.position)
        })
    }

    pub(super) fn is_promotion_shown(&self) -> bool {
        self.promotion.as_ref().is_some_and(|promotion| promotion.shown.is_there())
    }

    pub(super) fn animate_promotion(&mut self) {
        let is_due = self.is_promotion_due();
        if let Some(promotion) = &mut self.promotion {
            promotion.shown.set(is_due);
        }
    }

    pub(super) fn render_promotion(
        &self,
        layout: &Layout,
        window: &Window,
        cx: &Context<Self>,
    ) -> Option<Stateful<Div>> {
        let promotion = self.promotion.as_ref()?;
        let look = promotion.shown.look(cx)?;
        look.follow(window);
        let label = div()
            .id(GROUP)
            .group(GROUP)
            .absolute()
            .top(px(TOP + self.below_title(UNDER_TITLE)))
            .left(px(layout.side))
            .opacity(look.value)
            .rounded(px(12.0))
            .bg(black(0.6))
            .text_size(px(14.0))
            .line_height(px(20.0))
            .font_weight(FontWeight::MEDIUM);
        let text = div().px_2().py_1().rounded(px(12.0)).child(promotion.text.clone());
        Some(match promotion.help.clone() {
            None => label.child(text),
            Some(help) => label
                .when(self.is_pip(), InteractiveElement::occlude)
                .cursor_pointer()
                .child(text.group_hover(GROUP, |style| style.bg(white(0.1))))
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_click(cx.listener(move |this, _, _, cx| {
                    cx.stop_propagation();
                    open_in_browser(&help, cx);
                    this.set_playing(false, cx);
                })),
        })
    }
}

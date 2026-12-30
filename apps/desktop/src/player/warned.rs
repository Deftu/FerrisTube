use anyhow::Error;
use ferristube_innertube::Refused;
use gpui::prelude::*;
use gpui::{
    AnyElement, Context, Div, FontWeight, MouseButton, Pixels, SharedString, Stateful, div, px, transparent_black,
};

use super::view::{PlayerView, Stage};
use crate::theme::{black, white};

// For when YouTube doesn't name the button.
pub const AGREE: &str = "I understand and wish to proceed";
// A smaller player only has room for the main line.
const DETAIL_FROM: f32 = 320.0;

// What YouTube says before a video on a sensitive topic.
pub struct Warned {
    reason: SharedString,
    detail: Option<SharedString>,
    agree: SharedString,
}

impl Warned {
    pub fn read(error: &Error) -> Option<Self> {
        let refused = error.downcast_ref::<Refused>()?;
        let warning = refused.warning.as_ref()?;
        Some(Self {
            reason: refused.reason.clone().into(),
            detail: warning.detail.clone().map(Into::into),
            agree: warning.agree.clone().map_or_else(|| AGREE.into(), Into::into),
        })
    }

    // Over all of the picture. What the button does is up to the view.
    pub fn view(&self, width: Pixels, radius: Pixels, on_agree: impl FnOnce(Stateful<Div>) -> Stateful<Div>) -> Div {
        let is_roomy = width >= px(DETAIL_FROM);
        let agree = div()
            .id("agree-to-warning")
            .aria_label(self.agree.clone())
            .tab_index(0)
            .px_4()
            .py(px(6.0))
            .rounded(px(18.0))
            .border_2()
            .border_color(transparent_black())
            .focus_visible(|style| style.border_color(white(1.0)))
            .bg(white(0.1))
            .hover(|style| style.bg(white(0.2)))
            .cursor_pointer()
            .text_size(px(if is_roomy { 14.0 } else { 12.0 }))
            .font_weight(FontWeight::MEDIUM)
            .child(self.agree.clone());
        div()
            .absolute()
            .inset_0()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap_4()
            .px_8()
            .rounded(radius)
            .bg(black(0.8))
            .text_center()
            .selectable(true)
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .when(!is_roomy, |message| message.px_4().gap_2())
            .child(div().max_w(px(640.0)).text_size(px(if is_roomy { 18.0 } else { 12.0 })).child(self.reason.clone()))
            .children(
                self.detail
                    .clone()
                    .filter(|_| is_roomy)
                    .map(|detail| div().max_w(px(640.0)).text_size(px(14.0)).text_color(white(0.7)).child(detail)),
            )
            .child(on_agree(agree))
    }
}

impl PlayerView {
    // Whether the error is a warning. The video waits for the person then, and nothing plays instead of it.
    pub(super) fn warn(&mut self, error: &Error) -> bool {
        let Some(warned) = Warned::read(error) else { return false };
        self.stage = Stage::Warned(warned);
        true
    }

    fn agree(&mut self, cx: &mut Context<Self>) {
        if let Some(video_id) = &self.video_id {
            self.backend.youtube.agree_to_warning(video_id);
            self.is_held_back = false;
            self.retry(cx);
        }
    }

    pub(super) fn render_warning(&self, radius: Pixels, cx: &Context<Self>) -> Option<AnyElement> {
        let Stage::Warned(warned) = &self.stage else { return None };
        let view = warned.view(self.area.width, radius, |button| {
            button.when(self.is_pip(), InteractiveElement::occlude).on_click(cx.listener(|this, _, window, cx| {
                cx.stop_propagation();
                window.focus(&this.focus, cx);
                this.agree(cx);
            }))
        });
        Some(view.into_any_element())
    }
}

use std::cell::RefCell;
use std::rc::Rc;

use gpui::prelude::*;
use gpui::{App, Div, Pixels, div, px};

use crate::motion::{GLIDE_TIME, SLIDE, Transition};

// A box that glides from the height it had to the one its new content needs.
#[derive(Clone, Default)]
pub struct Stretch(Rc<RefCell<State>>);

#[derive(Default)]
struct State {
    height: Pixels,
    glide: Option<Glide>,
}

struct Glide {
    value: Transition,
    // The height of the content if there is none.
    to: Option<Pixels>,
    // The first frame still has the height from before, and finds out where to go.
    has_target: bool,
}

impl Stretch {
    pub fn height(&self) -> Pixels {
        self.0.borrow().height
    }

    // Goes right before the content changes.
    pub fn start(&self, cx: &App) {
        self.glide(None, cx);
    }

    // For content that only goes once the box has closed over it.
    pub fn close_to(&self, height: Pixels, cx: &App) {
        self.glide(Some(height), cx);
    }

    fn glide(&self, to: Option<Pixels>, cx: &App) {
        let mut state = self.0.borrow_mut();
        let now = state.glide.as_ref().map_or(f32::from(state.height), |glide| glide.value.value());
        state.glide = (!cx.reduce_motion()).then(|| Glide { value: Transition::at(now), to, has_target: false });
    }

    pub fn stop(&self) {
        self.0.borrow_mut().glide = None;
    }

    // Whether the content from before is still needed. Ask before every `view`.
    pub fn is_closing(&self) -> bool {
        self.settle();
        self.0.borrow().glide.as_ref().is_some_and(|glide| glide.to.is_some())
    }

    fn settle(&self) {
        let mut state = self.0.borrow_mut();
        if state.glide.as_ref().is_some_and(|glide| glide.has_target && !glide.value.is_running()) {
            state.glide = None;
        }
    }

    pub fn view(&self, content: impl IntoElement) -> Div {
        let is_closing = self.0.borrow().glide.as_ref().is_some_and(|glide| glide.to.is_some());
        // The content was already chosen for this frame.
        if !is_closing {
            self.settle();
        }
        let height = self.0.borrow().glide.as_ref().map(|glide| px(glide.value.value()));
        let state = self.0.clone();
        div()
            .w_full()
            .when_some(height, |view, height| view.h(height).flex_none().overflow_hidden())
            .child(div().w_full().child(content))
            .on_children_prepainted(move |children, window, _| {
                let Some(content) = children.first() else { return };
                let state = &mut *state.borrow_mut();
                let Some(glide) = &mut state.glide else {
                    state.height = content.size.height;
                    return;
                };
                state.height = height.unwrap_or(content.size.height);
                glide.value.go(f32::from(glide.to.unwrap_or(content.size.height)), GLIDE_TIME, SLIDE);
                glide.has_target = true;
                window.request_animation_frame();
            })
    }
}

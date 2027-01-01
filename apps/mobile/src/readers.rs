use std::ops::Range;
use std::rc::Rc;

use gpui::prelude::*;
use gpui::{AccessibleAction, App, Div, Orientation, Role, SharedString, Stateful, StatefulInteractiveElement, div};

// For a slider that somebody can't see or can't hold.
pub trait Spoken: StatefulInteractiveElement {
    // How far it is, and what moves it by one step. That is negative on the way back.
    fn slides(self, value: f64, range: Range<f64>, step: f64, move_by: impl Fn(f64, &mut App) + 'static) -> Self {
        let move_by = Rc::new(move_by);
        // Screen readers on Android scroll a slider, others change its value.
        let actions = [
            (AccessibleAction::ScrollLeft, -step),
            (AccessibleAction::Decrement, -step),
            (AccessibleAction::ScrollRight, step),
            (AccessibleAction::Increment, step),
        ];
        let slider = self
            .role(Role::Slider)
            .aria_orientation(Orientation::Horizontal)
            .aria_numeric_value(value.clamp(range.start, range.end.max(range.start)))
            .aria_min_numeric_value(range.start)
            .aria_max_numeric_value(range.end)
            .aria_numeric_value_step(step);
        actions.into_iter().fold(slider, |slider, (action, way)| {
            let move_by = move_by.clone();
            slider.on_a11y_action(action, move |_, _, cx| move_by(way, cx))
        })
    }
}

impl<T: StatefulInteractiveElement> Spoken for T {}

// Words that no button or row around them says. A screen reader only finds what has a role.
pub fn said(role: Role, text: SharedString) -> Stateful<Div> {
    div().id(text.clone()).role(role).aria_label(text.clone()).child(text)
}

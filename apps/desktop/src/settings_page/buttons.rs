use gpui::prelude::*;
use gpui::{Div, ElementId, SharedString, Stateful};

use crate::buttons::{idle_pill, pill, strong};
use crate::theme::Theme;

pub fn button(id: impl Into<ElementId>, label: impl Into<SharedString>, theme: &Theme) -> Stateful<Div> {
    pill(id, theme).child(label.into())
}

// Goes with a field. It does nothing until there's something to send.
pub fn submit(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    is_ready: bool,
    is_active: bool,
    theme: &Theme,
) -> Stateful<Div> {
    let submit = if is_ready { strong(id, theme) } else { idle_pill(id, theme) };
    submit.tab_stop(is_active && is_ready).child(label.into())
}

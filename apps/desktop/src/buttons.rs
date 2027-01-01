use gpui::prelude::*;
use gpui::{
    AnimationExt, AnimationPhase, AnyElement, Div, ElementId, Rgba, SharedString, SpringAnimation, Stateful, px,
};

use crate::form::GLIDE;
use crate::icons::Icon;
use crate::theme::Theme;
use crate::tooltip::tooltip;

pub use ferristube_ui::buttons::{BUTTON, idle_pill, outlined, pill, plain, strong, tinted};

pub const BUTTON_ICON: f32 = 24.0;

pub fn round(id: impl Into<ElementId>, icon: Icon, label: impl Into<SharedString>, theme: &Theme) -> Stateful<Div> {
    let label = label.into();
    pill(id, theme)
        .w(px(BUTTON))
        .p_0()
        .justify_center()
        .aria_label(label.clone())
        .tooltip(tooltip(label))
        .child(icon.view(BUTTON_ICON, theme.text))
}

// Of a chip that filters what is below it. They fade over when another one is chosen. Chips side by side with the same
// `index` would share one animation, which never ends then.
pub fn chip_colors(chip: Stateful<Div>, index: usize, is_selected: bool, theme: &Theme) -> AnyElement {
    let (background, text) = ([theme.chip, theme.inverse], [theme.text, theme.inverse_text]);
    let spring = SpringAnimation::new(GLIDE).to(AnimationPhase::from(is_selected));
    let colors = move |chip: Stateful<Div>, phase: AnimationPhase| {
        let between = |[from, to]: [Rgba; 2]| phase.interpolate_clamped(from, to);
        chip.bg(between(background)).text_color(between(text))
    };
    chip.with_spring(("chip-colors", index), spring, colors).into_any_element()
}

use gpui::prelude::*;
use gpui::{Context, Div, KeyDownEvent, div};

use super::options::{Range, arrow, label};
use super::rows::{dependent, row};
use super::{OptionId, SettingsPage};
use crate::form::{focusable, slider};
use crate::settings::Settings;
use crate::slider::Slide;
use crate::theme::Theme;

// The rows' ids are only told apart within a page.
const PAGE: &str = "playback";

// A setting with a slider.
#[derive(Clone, Copy)]
pub struct Number {
    pub id: &'static str,
    pub name: &'static str,
    pub description: Option<&'static str>,
    pub range: Range,
    pub unit: &'static str,
    pub get: fn(&Settings) -> f64,
    pub set: fn(&mut Settings, f64),
}

impl SettingsPage {
    // `needed` is whether the setting above, which it belongs to, is on.
    pub(super) fn render_setting_number(
        &self,
        number: &'static Number,
        needed: Option<bool>,
        theme: &Theme,
        cx: &Context<Self>,
    ) -> Div {
        let Number { id, name, description, range, unit, .. } = *number;
        let (is_active, dragged_id): (_, OptionId) = (needed.unwrap_or(true), (PAGE, id));
        let now = (number.get)(cx.global::<Settings>());
        let this = cx.weak_entity();
        let base = self.reachable(focusable(id, theme), id, is_active);
        let is_dragged = self.dragged == Some(dragged_id);
        let slider = slider(base, range.fraction(now), label(now, unit), is_dragged, theme, move |slide, _, cx| {
            let _ = this.update(cx, |this, cx| {
                let (fraction, dragged) = match slide {
                    Slide::Start(fraction) | Slide::Move(fraction) => (fraction, Some(dragged_id)),
                    Slide::End(fraction) => (fraction, None),
                    Slide::Hover(_) | Slide::Leave => return,
                };
                this.dragged = dragged;
                this.set_number(number, range.at(fraction), cx);
            });
        });
        let slider = slider.when(is_active, |slider| {
            slider.on_key_down(cx.listener(move |this, event: &KeyDownEvent, _, cx| {
                if let Some(steps) = arrow(event, cx) {
                    cx.stop_propagation();
                    this.set_number(number, range.round(now + f64::from(steps) * range.step), cx);
                }
            }))
        });
        let row = row((id, 1_usize), name, description, theme).child(div().flex_none().child(slider));
        let row = dependent(self.marked(row, id, theme, cx), is_active);
        row.when(needed.is_some(), |row| row.pl_6())
    }

    fn set_number(&mut self, number: &Number, value: f64, cx: &mut Context<Self>) {
        (number.set)(cx.global_mut::<Settings>(), value);
        // Once at the end of a drag is enough.
        if self.dragged.is_none() {
            cx.global::<Settings>().save(cx);
        }
        cx.notify();
    }
}

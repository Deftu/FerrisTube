use ferristube_extension::{Choice, Info, Kind, OptionInfo, Options, Value};
use gpui::prelude::*;
use gpui::{
    AnimationExt, AnimationPhase, AnyElement, App, Context, Div, KeyDownEvent, SharedString, SpringAnimation, Window,
    div,
};

use super::SettingsPage;
use super::list::ListRow;
use super::rows::{card, dependent, heading, row};
use super::secret::SecretRow;
use crate::extensions::Extensions;
use crate::form::{GLIDE, dropdown, focusable, menu, menu_entry, slider};
use crate::page_direction::arrow_key;
use crate::settings::Settings;
use crate::slider::Slide;
use crate::theme::Theme;

pub const INACTIVE: f32 = 0.5;

// One option, while it's drawn.
#[derive(Clone, Copy)]
struct Shown<'a> {
    info: &'static Info,
    option: &'static OptionInfo,
    options: &'a Options,
    is_active: bool,
}

impl SettingsPage {
    pub(super) fn set_option(&mut self, info: &'static Info, id: &'static str, value: Value, cx: &mut Context<Self>) {
        Extensions::change(info, |choices| choices.options.set(id, value), cx);
        // Once at the end of a drag is enough.
        if self.dragged.is_none() {
            cx.global::<Settings>().save(cx);
        }
        cx.notify();
    }

    pub(super) fn render_options(
        &self,
        info: &'static Info,
        is_active: bool,
        theme: &Theme,
        window: &Window,
        cx: &Context<Self>,
    ) -> Div {
        let unchanged = Options::default();
        let saved = cx.global::<Settings>().extensions.get(info.id);
        let options = saved.map_or(&unchanged, |choices| &choices.options);
        let groups = info.options.chunk_by(|_, next| !matches!(next.kind, Kind::Heading)).map(|group| {
            let title = match group.first() {
                Some(first) if matches!(first.kind, Kind::Heading) => heading(first.name, first.description, theme),
                _ => heading("Options", None, theme),
            };
            div().child(title).child(card(theme).children(group.iter().filter_map(|option| {
                let is_available = cx.global::<Extensions>().is_available(info, option.id, options);
                let shown = Shown { info, option, options, is_active: is_active && is_available };
                let row = self.render_option(shown, theme, window, cx)?;
                // All of them are grey already while the extension is off.
                Some(dependent(row, is_available || !is_active))
            })))
        });
        let groups = div().children(groups).with_spring(
            "options",
            SpringAnimation::new(GLIDE).to(AnimationPhase::from(is_active)),
            |groups, phase| groups.opacity(phase.interpolate_clamped(INACTIVE, 1.0)),
        );
        div().relative().child(groups).when(!is_active, |groups| {
            groups.child(div().id("inactive").absolute().inset_0().block_mouse_except_scroll())
        })
    }

    fn render_option(&self, shown: Shown, theme: &Theme, window: &Window, cx: &Context<Self>) -> Option<AnyElement> {
        let Shown { info, option, options, is_active } = shown;
        let control = match option.kind {
            Kind::Heading => return None,
            Kind::Switch { .. } => {
                let is_on = options.is_on(info, option.id);
                let row = self
                    .switch_row(option.id, option.name, option.description, is_on, is_active, theme, cx)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.set_option(info, option.id, Value::Switch(!is_on), cx);
                    }));
                return Some(row.into_any_element());
            }
            Kind::Secret { link } => {
                let OptionInfo { id, name, description, .. } = *option;
                let row = SecretRow { info, id, name, description, link, is_active };
                return Some(self.render_secret(row, theme, window, cx)?.into_any_element());
            }
            Kind::List { .. } => {
                let OptionInfo { id, name, description, .. } = *option;
                let row = ListRow { info, id, name, description, is_active };
                return Some(self.render_list(row, theme, window, cx)?.into_any_element());
            }
            Kind::Text { .. } => self.render_text((info.id, option.id), is_active, theme, window, cx)?,
            Kind::Choice { choices, .. } => self.render_choice(shown, choices, theme, window, cx),
            Kind::Number { min, max, step, unit, .. } => {
                self.render_number(shown, Range { min, max, step }, unit, theme, cx)
            }
        };
        let row = row((option.id, 1_usize), option.name, option.description, theme).child(control);
        Some(self.marked(row, option.id, theme, cx).into_any_element())
    }

    fn render_number(&self, shown: Shown, range: Range, unit: &str, theme: &Theme, cx: &Context<Self>) -> Div {
        let Shown { info, option, options, is_active } = shown;
        let id = (info.id, option.id);
        let number = options.number(info, option.id);
        let this = cx.weak_entity();
        let base = self.reachable(focusable(option.id, theme), option.id, is_active);
        let slider = slider(
            base,
            range.fraction(number),
            label(number, unit),
            self.dragged == Some(id),
            theme,
            move |slide, _, cx| {
                let _ = this.update(cx, |this, cx| {
                    let (fraction, dragged) = match slide {
                        Slide::Start(fraction) | Slide::Move(fraction) => (fraction, Some(id)),
                        Slide::End(fraction) => (fraction, None),
                        Slide::Hover(_) | Slide::Leave => return,
                    };
                    this.dragged = dragged;
                    this.set_option(info, option.id, Value::Number(range.at(fraction)), cx);
                });
            },
        )
        .on_key_down(cx.listener(move |this, event: &KeyDownEvent, _, cx| {
            if let Some(steps) = arrow(event, cx) {
                cx.stop_propagation();
                let number = range.round(number + f64::from(steps) * range.step);
                this.set_option(info, option.id, Value::Number(number), cx);
            }
        }));
        div().flex_none().child(slider)
    }

    fn render_choice(
        &self,
        shown: Shown,
        choices: &'static [Choice],
        theme: &Theme,
        window: &Window,
        cx: &Context<Self>,
    ) -> Div {
        let Shown { info, option, options, is_active } = shown;
        let id = (info.id, option.id);
        let is_open = self.open_menu == Some(id);
        let chosen = options.choice(info, option.id);
        let chosen = choices.iter().position(|choice| choice.id == chosen).unwrap_or(0);
        let name = choices.get(chosen).map_or("", |choice| choice.name);
        let button = self
            .reachable(dropdown(option.id, name, theme), option.id, is_active)
            .on_click(cx.listener(move |this, _, _, cx| {
                this.open_menu = (this.open_menu != Some(id)).then_some(id);
                cx.notify();
            }))
            // Like the system's own: the arrows go through the choices, open or not. Down is the next one here.
            .on_key_down(cx.listener(move |this, event: &KeyDownEvent, _, cx| {
                let Some(steps) = arrow(event, cx) else { return };
                cx.stop_propagation();
                let is_vertical = matches!(event.keystroke.key.as_str(), "up" | "down");
                let steps = if is_vertical { -steps } else { steps };
                if let Some(choice) = chosen.checked_add_signed(steps as isize).and_then(|at| choices.get(at)) {
                    this.set_option(info, option.id, Value::Choice(choice.id.to_owned()), cx);
                }
            }));
        let menu = is_open.then(|| {
            let entries = choices.iter().enumerate().map(|(index, choice)| {
                menu_entry(index, choice.name, index == chosen, theme).on_click(cx.listener(move |this, _, _, cx| {
                    this.open_menu = None;
                    this.set_option(info, option.id, Value::Choice(choice.id.to_owned()), cx);
                }))
            });
            let this = cx.weak_entity();
            menu(entries.collect(), theme, window, move |_, cx| {
                let _ = this.update(cx, |this, cx| this.close_menu(cx));
            })
        });
        div().relative().flex_none().child(button).children(menu)
    }
}

#[derive(Clone, Copy)]
pub struct Range {
    pub min: f64,
    pub max: f64,
    pub step: f64,
}

impl Range {
    pub fn fraction(self, number: f64) -> f32 {
        ((number - self.min) / (self.max - self.min)).clamp(0.0, 1.0) as f32
    }

    pub fn at(self, fraction: f32) -> f64 {
        self.round(self.min + f64::from(fraction) * (self.max - self.min))
    }

    pub fn round(self, number: f64) -> f64 {
        let Self { min, max, step } = self;
        let number = if step > 0.0 { min + ((number - min) / step).round() * step } else { number };
        // Steps like 0.05 can't be added up exactly.
        ((number * 1000.0).round() / 1000.0).clamp(min, max)
    }
}

pub fn arrow(event: &KeyDownEvent, cx: &App) -> Option<i32> {
    let modifiers = event.keystroke.modifiers;
    if modifiers.control || modifiers.alt || modifiers.shift || modifiers.platform {
        return None;
    }
    match arrow_key(&event.keystroke.key, cx) {
        "left" | "down" => Some(-1),
        "right" | "up" => Some(1),
        _ => None,
    }
}

pub fn label(number: f64, unit: &str) -> SharedString {
    let gap = if unit.chars().next().is_some_and(char::is_alphabetic) && unit != "x" { " " } else { "" };
    format!("{number}{gap}{unit}").into()
}

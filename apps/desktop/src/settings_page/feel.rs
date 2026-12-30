use ferristube_gpui_sys::{SYSTEM, can_stay_on_top};
use gpui::prelude::*;
use gpui::{Context, Div, KeyDownEvent, Window, div};

use super::general::Choice;
use super::options::{Range, arrow, label};
use super::rows::{card, dependent, heading, row};
use super::{OptionId, SettingsPage};
use crate::background::IS_SUPPORTED as CAN_RUN_IN_BACKGROUND;
use crate::feel::{
    Animations, FRAME_RATES, FrameRate, OpensAs, PerRow, SCROLL_SPEEDS, SEE_THROUGH, SIZES, SPEEDS, SavedFeel,
    TOOLTIP_DELAYS,
};
use crate::form::{focusable, slider};
use crate::preferences::Preferences;
use crate::settings::Settings;
use crate::slider::Slide;
use crate::theme::{Appearance, Theme};

// Tells the menus and sliders of this page from those of extensions.
const PAGE: &str = "feel";

// The id, the name, the description, and more words for the search.
type About = (&'static str, &'static str, &'static str, &'static str);

const THEME: About = ("theme", "Theme", "", "dark light black oled amoled device mode colours colors appearance");
const SEEN_THROUGH: About = (
    "see-through",
    "See-through window",
    "Shows what's behind FerrisTube, blurred if your desktop does that. Videos, pictures and menus stay solid.",
    "transparent transparency translucent opacity blur glass wayland appearance",
);
const SIZE: About = (
    "size",
    "Size of everything",
    "Text, pictures and buttons. If your screen is too small for the size you choose, FerrisTube uses the largest one \
     that fits.",
    "zoom scale scaling bigger larger smaller text font ui dpi appearance",
);
const PER_ROW: About = (
    "per-row",
    "Videos per row",
    "On Home, in Subscriptions and on channel pages.",
    "columns grid thumbnails larger smaller density compact appearance",
);
const FRAME_RATE: About = (
    "frame-rate",
    "Frame rate",
    "How often FerrisTube can draw in a second. If you have several monitors, this can be the rate of a faster one \
     than the one FerrisTube is on. Videos keep their own frame rate, even if it's higher.",
    "fps hz hertz refresh rate vsync cap limit lag smooth stutter performance gpu",
);
const CUSTOM_RATE: About =
    ("custom-frame-rate", "Custom frame rate", "", "fps hz hertz refresh rate cap limit performance");
const SLOWS_BEHIND: About = (
    "slows-behind",
    "Limit when FerrisTube isn't in front",
    "Draws up to 30 times a second while you use another window.",
    "fps hz frame rate background unfocused inactive performance lag gpu cap",
);
const SLOWS_ON_BATTERY: About = (
    "slows-on-battery",
    "Limit on battery",
    "Draws up to 60 times a second while your computer isn't plugged in.",
    "fps hz frame rate power laptop saver performance cap",
);
const SHOWS_RATE: About = (
    "shows-frame-rate",
    "Show frame rate",
    "In the lower left corner. It shows 0 while nothing on screen changes, because FerrisTube draws nothing then.",
    "fps hz counter meter lag performance",
);
const ANIMATIONS: About = (
    "animations",
    "Animations",
    "When they're off, menus and pages change at once, and videos don't play when you hover over them.",
    "motion reduce fade transition lag accessibility",
);
const ANIMATION_SPEED: About = (
    "animation-speed",
    "Animation speed",
    "Full screen has its own speed, under Playback.",
    "animations motion fast slow faster slower transition lag",
);
const SMOOTH: About = (
    "smooth-scrolling",
    "Smooth scrolling",
    "The page glides when you turn the mouse wheel. When it's off, it jumps.",
    "scroll wheel mouse glide lag",
);
const SCROLL_SPEED: About = (
    "scrolling-speed",
    "Scrolling speed",
    SYSTEM.words(
        "For the mouse wheel. 100% is what you chose in Windows.",
        "For the mouse wheel. 100% is the usual speed.",
    ),
    "scroll wheel mouse fast slow lines sensitivity",
);
const MIDDLE_CLICK: About = (
    "middle-click-scrolling",
    "Scroll with the middle mouse button",
    "Click the wheel and move the mouse to scroll.",
    "scroll wheel autoscroll auto-scroll middle-click",
);
const TOOLTIPS: About = (
    "tooltips",
    "Show tooltips",
    "The small texts that say what a button does when you point at it.",
    "tooltip hint hover label",
);
const TOOLTIP_DELAY: About = ("tooltip-delay", "Delay", "", "tooltip tooltips hint hover wait time");
const OPENS_AS: About =
    ("opens-as", "Window when FerrisTube starts", "", "size position remember maximized startup launch open window");
const ON_TOP: About =
    ("stays-on-top", "Keep on top", "The window stays above all others.", "always on top pin window above");
const WITH_WINDOWS: About = (
    "starts-with-windows",
    SYSTEM.words("Start with Windows", "Start when you sign in"),
    SYSTEM.words(
        "FerrisTube starts as an icon beside the clock when you sign in to your computer. This needs “Keep running in \
         the background” in General.",
        if SYSTEM.has_menu_bar {
            "FerrisTube starts as an icon in the menu bar when you sign in to your computer. This needs “Keep running \
             in the background” in General."
        } else {
            "FerrisTube starts as an icon beside the clock when you sign in to your computer. This needs “Keep running \
             in the background” in General, and a desktop with a place for such icons."
        },
    ),
    "startup autostart boot launch login automatically tray window",
);

type Switch = fn(&mut SavedFeel) -> &mut bool;

struct Number {
    range: Range,
    unit: &'static str,
    value: fn(&mut SavedFeel) -> &mut u16,
}

const fn range((min, max): (u16, u16), step: f64) -> Range {
    Range { min: min as f64, max: max as f64, step }
}

pub fn searchable() -> impl Iterator<Item = &'static About> {
    const ALL: &[About] = &[
        THEME,
        SEEN_THROUGH,
        SIZE,
        PER_ROW,
        FRAME_RATE,
        CUSTOM_RATE,
        SLOWS_BEHIND,
        SLOWS_ON_BATTERY,
        SHOWS_RATE,
        ANIMATIONS,
        ANIMATION_SPEED,
        SMOOTH,
        SCROLL_SPEED,
        MIDDLE_CLICK,
        TOOLTIPS,
        TOOLTIP_DELAY,
        OPENS_AS,
        ON_TOP,
        WITH_WINDOWS,
    ];
    ALL.iter()
        .filter(|about| CAN_RUN_IN_BACKGROUND || about.0 != WITH_WINDOWS.0)
        .filter(|about| SYSTEM.sees_through || about.0 != SEEN_THROUGH.0)
}

impl SettingsPage {
    pub(super) fn render_feel(&self, theme: &Theme, window: &Window, cx: &Context<Self>) -> Div {
        let settings = cx.global::<Settings>();
        let feel = &settings.feel;
        let is_custom = feel.frame_rate == FrameRate::Custom;
        let is_moving = !cx.reduce_motion();
        let custom = Number { range: range(FRAME_RATES, 1.0), unit: "", value: |feel| &mut feel.custom_frame_rate };
        let animation = Number { range: range(SPEEDS, 5.0), unit: "%", value: |feel| &mut feel.animation_speed };
        let scrolling =
            Number { range: range(SCROLL_SPEEDS, 10.0), unit: "%", value: |feel| &mut feel.scrolling_speed };
        let delay = Number { range: range(TOOLTIP_DELAYS, 100.0), unit: "ms", value: |feel| &mut feel.tooltip_delay };
        let runs_in_background = settings.keeps_running;
        let stays_on_top = can_stay_on_top(window);
        let see_through = Number { range: range(SEE_THROUGH, 5.0), unit: "%", value: |feel| &mut feel.see_through };
        div()
            .child(heading("Appearance", None, theme))
            .child(
                card(theme)
                    .child(self.render_theme(theme, window, cx))
                    .when(SYSTEM.sees_through, |rows| {
                        let row = self.render_slider(SEEN_THROUGH, &see_through, None, theme, cx);
                        rows.child(dependent(row, window.can_show_backdrop()))
                    })
                    .child(self.render_size(theme, window, cx))
                    .child(self.render_choices(
                        PER_ROW,
                        PerRow::ALL,
                        PerRow::name,
                        |feel| &mut feel.per_row,
                        theme,
                        window,
                        cx,
                    )),
            )
            .child(heading("Frame rate", None, theme))
            .child(
                card(theme)
                    .child(self.render_choices(
                        FRAME_RATE,
                        FrameRate::ALL,
                        FrameRate::name,
                        |feel| &mut feel.frame_rate,
                        theme,
                        window,
                        cx,
                    ))
                    .child(self.render_slider(CUSTOM_RATE, &custom, Some(is_custom), theme, cx))
                    .child(self.render_switch(SLOWS_BEHIND, |feel| &mut feel.slows_behind, true, theme, cx))
                    .child(self.render_switch(SLOWS_ON_BATTERY, |feel| &mut feel.slows_on_battery, true, theme, cx))
                    .child(self.render_switch(SHOWS_RATE, |feel| &mut feel.shows_frame_rate, true, theme, cx)),
            )
            .child(heading("Animations", None, theme))
            .child(
                card(theme)
                    .child(self.render_choices(
                        ANIMATIONS,
                        Animations::ALL,
                        Animations::name,
                        |feel| &mut feel.animations,
                        theme,
                        window,
                        cx,
                    ))
                    .child(self.render_slider(ANIMATION_SPEED, &animation, Some(is_moving), theme, cx)),
            )
            .child(heading("Scrolling", None, theme))
            .child(
                card(theme)
                    .child(self.render_switch(SMOOTH, |feel| &mut feel.smooth_scrolling, true, theme, cx))
                    .child(self.render_slider(SCROLL_SPEED, &scrolling, None, theme, cx))
                    .child(self.render_switch(MIDDLE_CLICK, |feel| &mut feel.middle_click_scrolling, true, theme, cx)),
            )
            .child(heading("Tooltips", None, theme))
            .child(
                card(theme)
                    .child(self.render_switch(TOOLTIPS, |feel| &mut feel.tooltips, true, theme, cx))
                    .child(self.render_slider(TOOLTIP_DELAY, &delay, Some(feel.tooltips), theme, cx)),
            )
            .child(heading("Window", None, theme))
            .child(
                card(theme)
                    .child(self.render_choices(
                        OPENS_AS,
                        OpensAs::ALL,
                        OpensAs::name,
                        |feel| &mut feel.opens_as,
                        theme,
                        window,
                        cx,
                    ))
                    .child(self.render_switch(ON_TOP, |feel| &mut feel.stays_on_top, stays_on_top, theme, cx))
                    .when(CAN_RUN_IN_BACKGROUND, |rows| {
                        let start: Switch = |feel| &mut feel.starts_with_windows;
                        rows.child(self.render_switch(WITH_WINDOWS, start, runs_in_background, theme, cx))
                    }),
            )
    }

    fn change_feel(change: impl FnOnce(&mut SavedFeel), cx: &mut Context<Self>) {
        change(&mut cx.global_mut::<Settings>().feel);
        cx.global::<Settings>().save(cx);
        cx.notify();
    }

    fn feel_row(&self, about: About, control: Div, theme: &Theme, cx: &Context<Self>) -> impl IntoElement {
        let (id, name, description, _) = about;
        let row = row((id, 1_usize), name, (!description.is_empty()).then_some(description), theme).child(control);
        self.marked(row, id, theme, cx)
    }

    fn render_theme(&self, theme: &Theme, window: &Window, cx: &Context<Self>) -> impl IntoElement {
        let chosen = cx.global::<Settings>().appearance;
        let choice = Choice {
            menu: (PAGE, THEME.0),
            names: || Appearance::ALL.iter().map(|appearance| appearance.name().into()).collect(),
            count: Appearance::ALL.len(),
            chosen: Appearance::ALL.iter().position(|appearance| *appearance == chosen),
            name: chosen.name().into(),
        };
        let menu = self.render_dropdown(choice, theme, window, cx, |index, cx| {
            if let Some(appearance) = Appearance::ALL.get(index) {
                Preferences::set_appearance(*appearance, cx);
            }
        });
        self.feel_row(THEME, menu, theme, cx)
    }

    fn render_size(&self, theme: &Theme, window: &Window, cx: &Context<Self>) -> impl IntoElement {
        let chosen = cx.global::<Settings>().feel.size;
        let choice = Choice {
            menu: (PAGE, SIZE.0),
            names: || SIZES.iter().map(|size| format!("{size}%").into()).collect(),
            count: SIZES.len(),
            chosen: SIZES.iter().position(|size| *size == chosen),
            name: format!("{chosen}%").into(),
        };
        let menu = self.render_dropdown(choice, theme, window, cx, |index, cx| {
            if let Some(size) = SIZES.get(index) {
                Self::change_feel(|feel| feel.size = *size, cx);
            }
        });
        self.feel_row(SIZE, menu, theme, cx)
    }

    #[expect(clippy::too_many_arguments, reason = "everything a row shows")]
    fn render_choices<T: Copy + PartialEq + 'static>(
        &self,
        about: About,
        all: &'static [T],
        name: fn(T) -> &'static str,
        value: fn(&mut SavedFeel) -> &mut T,
        theme: &Theme,
        window: &Window,
        cx: &Context<Self>,
    ) -> impl IntoElement + use<T> {
        let chosen = *value(&mut cx.global::<Settings>().feel.clone());
        let choice = Choice {
            menu: (PAGE, about.0),
            names: || all.iter().map(|choice| name(*choice).into()).collect(),
            count: all.len(),
            chosen: all.iter().position(|choice| *choice == chosen),
            name: name(chosen).into(),
        };
        let menu = self.render_dropdown(choice, theme, window, cx, move |index, cx| {
            if let Some(chosen) = all.get(index) {
                Self::change_feel(|feel| *value(feel) = *chosen, cx);
            }
        });
        self.feel_row(about, menu, theme, cx).into_any_element()
    }

    fn render_switch(&self, about: About, value: Switch, is_active: bool, theme: &Theme, cx: &Context<Self>) -> Div {
        let is_on = *value(&mut cx.global::<Settings>().feel.clone());
        let (id, name, description, _) = about;
        let row = self.switch_row(id, name, Some(description), is_on, is_active, theme, cx).when(is_active, |row| {
            row.on_click(cx.listener(move |_, _, _, cx| Self::change_feel(|feel| *value(feel) = !is_on, cx)))
        });
        dependent(row, is_active)
    }

    // `needed` is whether the option above, which it depends on, is on.
    fn render_slider(
        &self,
        about: About,
        number: &Number,
        needed: Option<bool>,
        theme: &Theme,
        cx: &Context<Self>,
    ) -> Div {
        let Number { range, unit, value } = *number;
        let is_active = needed.unwrap_or(true);
        let id: OptionId = (PAGE, about.0);
        let now = f64::from(*value(&mut cx.global::<Settings>().feel.clone()));
        let this = cx.weak_entity();
        let base = self.reachable(focusable(about.0, theme), about.0, is_active);
        let is_dragged = self.dragged == Some(id);
        let slider = slider(base, range.fraction(now), label(now, unit), is_dragged, theme, move |slide, _, cx| {
            let _ = this.update(cx, |this, cx| {
                let (fraction, dragged) = match slide {
                    Slide::Start(fraction) | Slide::Move(fraction) => (fraction, Some(id)),
                    Slide::End(fraction) => (fraction, None),
                    Slide::Hover(_) | Slide::Leave => return,
                };
                this.dragged = dragged;
                this.set_feel_number(value, range.at(fraction), cx);
            });
        });
        let slider = slider.when(is_active, |slider| {
            slider.on_key_down(cx.listener(move |this, event: &KeyDownEvent, _, cx| {
                if let Some(steps) = arrow(event, cx) {
                    cx.stop_propagation();
                    this.set_feel_number(value, range.round(now + f64::from(steps) * range.step), cx);
                }
            }))
        });
        let row = self.feel_row(about, div().flex_none().child(slider), theme, cx);
        dependent(row, is_active).when(needed.is_some(), |row| row.pl_6())
    }

    fn set_feel_number(&mut self, value: fn(&mut SavedFeel) -> &mut u16, number: f64, cx: &mut Context<Self>) {
        *value(&mut cx.global_mut::<Settings>().feel) = number as u16;
        // Once at the end of a drag is enough.
        if self.dragged.is_none() {
            cx.global::<Settings>().save(cx);
        }
        cx.notify();
    }
}

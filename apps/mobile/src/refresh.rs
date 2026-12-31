use std::time::Duration;

use ferristube_phone_sys::{Haptic, haptic};
use ferristube_ui::icons::Icon;
use ferristube_ui::theme::Theme;
use gpui::prelude::*;
use gpui::{
    App, Div, Move, Pixels, Radians, TimedTransformation, Transformation, Window, div, moved, percentage, point, px,
};

use crate::motion::{HEADER, Spring};
use crate::over::Pulled;

// As Android's own circle does it.
const CIRCLE: f32 = 40.0;
const ICON: f32 = 22.0;
// It comes down by half the finger's way, and the list loads anew once it was this far down. There it waits.
const GIVES: f32 = 0.5;
const ENOUGH: f32 = 64.0;
const FARTHEST: f32 = 110.0;
const WAITS: f32 = 48.0;
const TURN: Duration = Duration::from_millis(1100);

// The circle that comes down when a list is pulled which is at its top.
pub struct Refresh {
    // In pixels below the header.
    place: Spring,
    is_armed: bool,
    is_loading: bool,
}

impl Refresh {
    pub fn new() -> Self {
        Self { place: Spring::at(0.0), is_armed: false, is_loading: false }
    }

    // Returns whether the list has to load now.
    pub fn on_pull(&mut self, pulled: Pulled, cx: &App) -> bool {
        match pulled {
            Pulled::Move(way) => {
                let place = (f32::from(way) * GIVES).min(FARTHEST);
                self.place = Spring::at(if self.is_loading { place.max(WAITS) } else { place });
                let is_armed = place >= ENOUGH;
                if is_armed && !self.is_armed && !self.is_loading {
                    haptic(Haptic::Tick);
                }
                self.is_armed = is_armed;
                false
            }
            Pulled::End { .. } => {
                let begins = self.is_armed && !self.is_loading;
                self.is_armed = false;
                self.is_loading |= begins;
                self.place.go(if self.is_loading { WAITS } else { 0.0 }, HEADER, cx);
                begins
            }
        }
    }

    // For a press on the tab, without a finger that pulls.
    pub fn start(&mut self, cx: &App) {
        self.is_loading = true;
        self.place.go(WAITS, HEADER, cx);
    }

    pub fn is_loading(&self) -> bool {
        self.is_loading
    }

    pub fn end(&mut self, cx: &App) {
        if self.is_loading {
            self.is_loading = false;
            self.place.go(0.0, HEADER, cx);
        }
    }

    // Below `top`, where the header ends.
    pub fn view(&self, top: Pixels, theme: &Theme, window: &Window) -> Option<Div> {
        let place = self.place.follow(window);
        if place <= 0.0 && !self.is_loading {
            return None;
        }
        let share = (place / ENOUGH).clamp(0.0, 1.0);
        let icon = Icon::Spinner.view(ICON, theme.text);
        let icon = if self.is_loading {
            icon.with_timed_transformation(TimedTransformation::rotation(TURN, Transformation::default()))
        } else {
            icon.with_transformation(Transformation::rotate(Radians::from(percentage(share))))
        };
        let circle = div()
            .size(px(CIRCLE))
            .flex()
            .items_center()
            .justify_center()
            .rounded_full()
            .shadow_md()
            .bg(theme.menu)
            .child(icon);
        let by = Move { shift: point(px(0.0), px(place)), opacity: share, ..Move::default() };
        let row = div().absolute().top(top - px(CIRCLE)).left_0().w_full().flex().justify_center();
        Some(row.child(moved(circle, by)))
    }
}

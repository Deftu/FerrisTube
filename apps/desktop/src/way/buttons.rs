use std::mem::take;
use std::time::Duration;

use ferristube_text as text;
use gpui::prelude::*;
use gpui::{App, ClickEvent, Context, MouseButton, MouseDownEvent, Pixels, Point, Window, div, point, px};

use super::{Toward, Way, WayEvent};
use crate::backend::Backend;
use crate::icons::Icon;
use crate::page_menu::MenuEntry;
use crate::theme::Theme;
use crate::top_bar::{BUTTON, round_button, way_count};
use crate::watch_page::TOP_BAR;

// How long a button is held down until it shows where it leads.
const HOLD: Duration = Duration::from_millis(400);
// The nearest pages. The website's own history has all others.
const LISTED: usize = 12;
const OFF: f32 = 0.35;
const ICON: f32 = 24.0;
// From the mouse to the edge of the menu, so that it starts below the button.
const TO_EDGE: f32 = 16.0;

// How wide they are together.
pub fn room(count: usize) -> f32 {
    count as f32 * BUTTON
}

impl Way {
    fn walk_by_click(&mut self, toward: Toward, cx: &mut Context<Self>) {
        self.hold = None;
        if !take(&mut self.was_held) {
            cx.emit(WayEvent::Walk(toward, 1));
        }
    }

    fn press(&mut self, toward: Toward, at: Point<Pixels>, window: &Window, cx: &mut Context<Self>) {
        self.was_held = false;
        self.hold = Some(cx.spawn_in(window, async move |this, cx| {
            cx.background_executor().timer(HOLD).await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.hold = None;
                this.was_held = true;
                this.open_menu(toward, at, window, cx);
            });
        }));
    }

    fn open_menu(&mut self, toward: Toward, at: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let this = cx.weak_entity();
        let entries = self.list(toward).iter().rev().take(LISTED).enumerate().map(|(index, visit)| {
            let this = this.clone();
            let walk = move |_: &mut Window, cx: &mut App| {
                let _ = this.update(cx, |_, cx| cx.emit(WayEvent::Walk(toward, index + 1)));
            };
            MenuEntry::new(visit.icon(), visit.label(cx), walk).cut_off()
        });
        let entries = entries.collect();
        let edge = if cx.direction().is_rtl() { at.x + px(TO_EDGE) } else { at.x - px(TO_EDGE) };
        self.menu.update(cx, |menu, cx| menu.open(point(edge, px(TOP_BAR - 4.0)), entries, window, cx));
    }

    fn button(&self, toward: Toward, theme: &Theme, cx: &Context<Self>) -> impl IntoElement + use<> {
        let (id, icon, name) = match toward {
            Toward::Back => ("way-back", Icon::ArrowBack, text::common::BACK.get()),
            Toward::Ahead => ("way-ahead", Icon::ArrowForward, text::way::FORWARD.get()),
        };
        if !self.has(toward) {
            let icon = icon.view(ICON, theme.text).opacity(OFF);
            return div().id(id).size(px(BUTTON)).flex().items_center().justify_center().aria_label(name).child(icon);
        }
        let button = round_button(id, icon, name, theme).rounded_full().aria_label(name);
        button
            .aria_description(text::way::HINT.get())
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                    // The keys go on working for the page after a click.
                    window.prevent_default();
                    this.press(toward, event.position, window, cx);
                }),
            )
            .on_mouse_up_out(MouseButton::Left, cx.listener(|this, _, _, _| this.hold = None))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                    window.prevent_default();
                    cx.stop_propagation();
                    this.open_menu(toward, event.position, window, cx);
                }),
            )
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.walk_by_click(toward, cx)))
    }
}

impl Render for Way {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let is_signed_in = cx.global::<Backend>().youtube.account().is_signed_in();
        let count = way_count(is_signed_in, window, cx);
        let theme = cx.global::<Theme>();
        let reload = (count > 2).then(|| {
            round_button("reload", Icon::Refresh, text::way::RELOAD.get(), theme)
                .rounded_full()
                .aria_label(text::way::RELOAD.get())
                .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
                .on_click(cx.listener(|_, _: &ClickEvent, _, cx| cx.emit(WayEvent::Reload)))
        });
        div()
            .relative()
            .flex()
            .flex_none()
            .child(self.button(Toward::Back, theme, cx))
            .children((count > 1).then(|| self.button(Toward::Ahead, theme, cx)))
            .children(reload)
            .child(self.menu.clone())
    }
}

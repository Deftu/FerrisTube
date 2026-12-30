use ferristube_tidy::Part;
use gpui::prelude::*;
use gpui::{Context, Div, ElementId, SharedString, Stateful, div, px};

use super::controls::wide_button;
use super::layout::Layout;
use super::menu::{Menu, setting_row};
use super::view::{PlayerEvent, PlayerView};
use crate::cards::spinner;
use crate::devices::{Devices, Target};
use crate::extensions::hides;
use crate::icons::Icon;
use crate::theme::white;

const TWO_LINES: f32 = 56.0;
// The list stands on the bar, so every TV that is found would push the rows above it up, under the mouse.
const ROOM_FOR_TVS: f32 = 2.0 * TWO_LINES;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DevicePick {
    Here,
    There(Target),
    Pair,
    // A TV, by its code.
    Link,
}

impl PlayerView {
    pub(super) fn render_devices_button(&self, layout: &Layout, cx: &Context<Self>) -> Option<Stateful<Div>> {
        let devices = Devices::of(cx).read(cx);
        if hides(Part::DevicesButton, cx) {
            return None;
        }
        let icon = if devices.chosen_target().is_some() { Icon::DevicesFilled } else { Icon::Devices };
        let button = wide_button("devices", icon, "Play on a TV or another device", layout);
        Some(button.on_click(cx.listener(|this, _, _, cx| {
            this.menu = (this.menu != Some(Menu::Devices)).then_some(Menu::Devices);
            cx.notify();
        })))
    }

    pub(super) fn devices_menu(&self, cx: &Context<Self>) -> Vec<Stateful<Div>> {
        let list = Devices::of(cx);
        let devices = list.read(cx);
        let chosen = devices.chosen_target();
        let pick = |pick: DevicePick| {
            cx.listener(move |this, _, _, cx| {
                cx.stop_propagation();
                if Devices::of(cx).read(cx).has_just_moved() {
                    return;
                }
                this.menu = None;
                cx.emit(PlayerEvent::Devices(pick));
                cx.notify();
            })
        };
        let mut rows = vec![
            device("this-device", "This computer".into(), None, chosen.is_none()).on_click(pick(DevicePick::Here)),
        ];
        for (index, row) in devices.rows(cx).into_iter().filter(|row| row.can_play).enumerate() {
            let entry = device(("device", index), row.name, Some(row.state), chosen == Some(row.id));
            rows.push(match row.is_connected {
                true => entry.on_click(pick(DevicePick::There(row.id))),
                false => entry.opacity(0.5).cursor_default(),
            });
        }
        let tvs = devices.tv_rows(cx).into_iter().enumerate().map(|(index, row)| {
            let entry = device(("tv", index), row.name, Some(row.state), chosen == Some(row.id));
            entry.on_click(pick(DevicePick::There(row.id)))
        });
        let mut tvs = tvs.collect::<Vec<_>>();
        let found = tvs.split_off(devices.linked_tvs().count().min(tvs.len()));
        rows.extend(tvs);
        let note = devices.expects_tvs().filter(|_| found.is_empty()).map(|is_early| {
            let row = setting_row("tv-search").tab_stop(false).cursor_default().text_color(white(0.7));
            match is_early {
                true => row.child(spinner(&self.dark)).child("Looking for TVs"),
                false => row.child(Icon::Info.view(24.0, white(0.7))).child("No TVs found on your network"),
            }
        });
        let is_searching = devices.expects_tvs().is_some();
        let found = div().id("found-tvs").flex_none().children(found).children(note);
        rows.push(found.when(is_searching, |found| found.min_h(px(ROOM_FOR_TVS))));
        let link = setting_row("link-tv").child(Icon::Link.view(24.0, white(1.0))).child("Link with TV code");
        rows.push(link.on_click(pick(DevicePick::Link)));
        let pair = setting_row("pair-device").child(Icon::Add.view(24.0, white(1.0))).child("Pair a device");
        rows.push(pair.on_click(pick(DevicePick::Pair)));
        rows
    }
}

fn device(id: impl Into<ElementId>, name: SharedString, state: Option<SharedString>, is_chosen: bool) -> Stateful<Div> {
    let state = state.map(|state| div().truncate().text_size(px(12.0)).text_color(white(0.7)).child(state));
    setting_row(id)
        .when(state.is_some(), |row| row.h(px(TWO_LINES)))
        .child(Icon::Devices.view(24.0, white(1.0)))
        .child(div().flex_1().min_w_0().child(div().truncate().child(name)).children(state))
        .when(is_chosen, |row| row.child(Icon::Check.view(20.0, white(1.0))))
}

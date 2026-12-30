use ferristube_innertube::Question;
use ferristube_streamer::Cover;
use gpui::prelude::*;
use gpui::{App, Context, Div, FontWeight, KeyDownEvent, SharedString, Window, div, px};

use super::SettingsPage;
use super::buttons::{button, submit};
use super::field::Field;
use super::rows::{card, heading, row, small};
use crate::devices::{Devices, Target};
use crate::icons::Icon;
use crate::streamer::covers;
use crate::text_input::TextInput;
use crate::theme::Theme;

const NAME: &str = "device-name";
const PAIR: &str = "pair-device";
const FORGET: &str = "forget-devices";
const LINK: &str = "link-tv";

// The id, the name, and other words to find it with.
pub const DEVICES: &[(&str, &str, &str)] = &[
    (NAME, "Name of this computer", "rename"),
    (PAIR, "Pair a device", "connect link phone computer remote control qr code nearby handover"),
    (LINK, "Link with TV code", "cast chromecast television console smart tv play on connect remote control"),
];

pub fn name_field(cx: &mut Context<SettingsPage>) -> Field {
    let name = Devices::own_name(cx);
    let input = cx.new(|cx| {
        let mut input = TextInput::new("The computer's own name", cx);
        input.set_text(name, cx);
        input
    });
    cx.observe(&input, |_, _, cx| cx.notify()).detach();
    Field::new(input, cx)
}

impl SettingsPage {
    fn save_device_name(&mut self, cx: &mut Context<Self>) {
        let name = self.device_name.input.read(cx).text().clone();
        Devices::of(cx).update(cx, |devices, cx| devices.rename(&name, cx));
        let name = Devices::own_name(cx);
        self.device_name.input.update(cx, |input, cx| input.set_text(name, cx));
        cx.notify();
    }

    fn ask_to_remove(&self, device: Target, name: &SharedString, window: &mut Window, cx: &mut Context<Self>) {
        let question = Question {
            title: format!("Remove {name}?"),
            lines: vec![
                match device {
                    Target::Device(_) => {
                        "It can't control this computer any more. To use it again, you have to pair it again."
                    }
                    Target::Tv(_) => "To play videos there again, you have to link it with a new code.",
                }
                .into(),
            ],
            answer: "Remove".into(),
        };
        self.confirm.update(cx, |confirm, cx| {
            let act = move |_: &mut Window, cx: &mut App| {
                Devices::of(cx).update(cx, |devices, _| devices.remove(device));
            };
            confirm.ask(question, act, window, cx);
        });
    }

    fn ask_to_forget(&self, window: &mut Window, cx: &mut Context<Self>) {
        let question = Question {
            title: "Forget all devices?".into(),
            lines: vec!["None of them can control this computer any more, until you pair them again.".into()],
            answer: "Forget all".into(),
        };
        self.confirm.update(cx, |confirm, cx| {
            let act = |_: &mut Window, cx: &mut App| {
                Devices::of(cx).update(cx, |devices, _| devices.forget_all());
            };
            confirm.ask(question, act, window, cx);
        });
    }

    fn render_tvs(&self, theme: &Theme, cx: &Context<Self>) -> Div {
        let list = Devices::of(cx);
        let devices = list.read(cx);
        if devices.are_tvs_damaged() {
            let start_over = button("tvs-start-over", "Start over", theme)
                .on_click(cx.listener(|_, _, _, cx| Devices::of(cx).update(cx, |devices, cx| devices.forget_tvs(cx))));
            let description = "Starting over forgets all of them, so you have to link them again.";
            return card(theme)
                .child(row("tvs-damaged", "Your TVs can't be read", Some(description), theme).child(start_over));
        }
        let linked: Vec<_> = devices.linked_tvs().map(Target::Tv).collect();
        let rows =
            devices.tv_rows(cx).into_iter().filter(|tv| linked.contains(&tv.id)).enumerate().map(|(index, tv)| {
                let (id, name) = (tv.id, tv.name.clone());
                let remove = button(("remove-tv", index), "Remove", theme)
                    .on_click(cx.listener(move |this, _, window, cx| this.ask_to_remove(id, &name, window, cx)));
                let rename = button(("rename-tv", index), "Rename", theme).on_click(cx.listener(move |_, _, _, cx| {
                    if let Target::Tv(tv) = id {
                        Devices::of(cx).update(cx, |devices, cx| devices.ask_to_rename(tv, cx));
                    }
                }));
                device_row(tv.name, tv.state, theme).child(rename).child(remove)
            });
        let link = self
            .reachable(button(LINK, "Link with TV code", theme), LINK, true)
            .on_click(cx.listener(|_, _, _, cx| Devices::of(cx).update(cx, |devices, cx| devices.ask_to_link(cx))));
        let actions = div().px_4().py_3().flex().flex_wrap().gap_2().child(link);
        card(theme)
            .children(rows)
            .when(linked.is_empty(), |card| card.child(small("You haven't linked a TV yet.", theme).px_4().pt_3()))
            .child(self.marked(actions.relative(), LINK, theme, cx))
    }

    pub(super) fn render_devices(&self, theme: &Theme, window: &Window, cx: &Context<Self>) -> Div {
        let list = Devices::of(cx);
        let devices = list.read(cx);
        let tvs = "They play videos in their own YouTube app, with the account that's signed in there.";
        let tvs = div().child(heading("Your TVs", Some(tvs), theme)).child(self.render_tvs(theme, cx));
        let page = div().child(
            div()
                .pt_2()
                .text_color(theme.text_secondary)
                .child("Paired devices can control playback here. They never see your account."),
        );
        if devices.is_damaged() {
            let start_over = button("devices-start-over", "Start over", theme)
                .on_click(cx.listener(|_, _, _, cx| Devices::of(cx).update(cx, |devices, cx| devices.start_over(cx))));
            let description = "Starting over forgets all of them, so you have to pair them again.";
            let damaged = row("devices-damaged", "Your devices can't be read", Some(description), theme);
            return page.child(div().pt_4()).child(card(theme).child(damaged.child(start_over))).child(tvs);
        }

        let is_new = *self.device_name.input.read(cx).text() != Devices::own_name(cx);
        let save = submit("save-device-name", "Save", is_new, true, theme);
        let save = if is_new { save.on_click(cx.listener(|this, _, _, cx| this.save_device_name(cx))) } else { save };
        let input = div().flex_1().min_w_0().h_full().child(self.device_name.input.clone());
        let name = div()
            .px_4()
            .pb_3()
            .flex()
            .items_center()
            .gap_2()
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                if event.keystroke.key == "enter" && this.device_name.is_focused(window, cx) {
                    this.save_device_name(cx);
                    cx.stop_propagation();
                }
            }))
            .child(self.device_name.view(true, theme, window, cx).flex_1().px_4().child(input))
            .child(save);
        let description = "What your other devices call it. Nobody else sees the name.";
        let name = match covers(Cover::Account, cx) {
            true => div().px_4().pb_3().text_color(theme.text_secondary).child("Hidden while Streamer mode is on"),
            false => name,
        };
        let name = div()
            .relative()
            .child(row("device-name-row", "Name of this computer", Some(description), theme))
            .child(name);

        let rows = devices.rows(cx);
        let has_any = !rows.is_empty();
        let rows = rows.into_iter().enumerate().map(|(index, device)| {
            let (id, name) = (device.id, device.name.clone());
            let remove = button(("remove-device", index), "Remove", theme)
                .on_click(cx.listener(move |this, _, window, cx| this.ask_to_remove(id, &name, window, cx)));
            device_row(device.name, device.state, theme).child(remove)
        });
        let pair = self
            .reachable(button(PAIR, "Pair a device", theme), PAIR, true)
            .on_click(cx.listener(|_, _, _, cx| Devices::of(cx).update(cx, |devices, cx| devices.ask_to_pair(cx))));
        let forget = has_any.then(|| {
            button(FORGET, "Forget all devices", theme)
                .on_click(cx.listener(|this, _, window, cx| this.ask_to_forget(window, cx)))
        });
        let actions = div().px_4().py_3().flex().flex_wrap().gap_2().child(pair).children(forget);
        let list = card(theme)
            .children(rows)
            .when(!has_any, |card| card.child(small("You haven't paired a device yet.", theme).px_4().pt_3()))
            .child(self.marked(actions.relative(), PAIR, theme, cx));
        page.child(heading("This computer", None, theme))
            .child(card(theme).child(self.marked(name, NAME, theme, cx)))
            .child(heading("Your devices", None, theme))
            .child(list)
            .child(tvs)
    }
}

fn device_row(name: SharedString, state: SharedString, theme: &Theme) -> Div {
    div().min_h(px(56.0)).px_4().py_2().flex().items_center().gap_4().child(Icon::Devices.view(24.0, theme.text)).child(
        div()
            .flex_1()
            .min_w_0()
            .child(div().truncate().font_weight(FontWeight::MEDIUM).child(name))
            .child(div().truncate().text_size(px(12.0)).text_color(theme.text_secondary).child(state)),
    )
}

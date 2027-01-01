use std::time::Duration;

use ferristube_backend::{Word, word};
use gpui::prelude::*;
use gpui::{
    ClipboardItem, Context, Div, Empty, Entity, EventEmitter, FocusHandle, Focusable, FontWeight, KeyDownEvent,
    MouseButton, SharedString, Stateful, Subscription, Task, Window, div, px,
};

use super::pairing::{Offer, Stage};
use super::qr::Qr;
use super::{Devices, shown_name};
use crate::buttons::pill;
use crate::cards::spinner;
use crate::dialog::{Dialog, FrameKey, dialog_button, frame_key};
use crate::form::focusable;
use crate::icons::Icon;
use crate::motion::Presence;
use crate::navigation::PageEvent;
use crate::text_input::{Edited, TextInput};
use crate::theme::Theme;

const WIDE: f32 = 600.0;
const NARROW: f32 = 440.0;
const QR: f32 = 222.0;
const LIST: f32 = 144.0;
const SECOND: Duration = Duration::from_secs(1);

// Pairs this computer with another device.
pub struct PairingWindow {
    devices: Entity<Devices>,
    presence: Presence,
    // Instead of the picture and the devices nearby.
    is_typing: bool,
    is_wrong: bool,
    field: Entity<TextInput>,
    // The picture and what it says.
    qr: Option<(String, Qr)>,
    clock: Option<Task<()>>,
    main: FocusHandle,
    other: FocusHandle,
    close: FocusHandle,
    // What had the focus before.
    back: Option<FocusHandle>,
    _subscriptions: [Subscription; 2],
}

impl EventEmitter<PageEvent> for PairingWindow {}

impl PairingWindow {
    pub fn new(cx: &mut Context<Self>) -> Self {
        let devices = Devices::of(cx);
        let field = cx.new(|cx| TextInput::new("Code from the other device", cx));
        let subscriptions = [
            cx.observe(&devices, |_, _, cx| cx.notify()),
            cx.subscribe(&field, |this, _, _: &Edited, cx| {
                this.is_wrong = false;
                cx.notify();
            }),
        ];
        Self {
            devices,
            presence: Presence::hidden(),
            is_typing: false,
            is_wrong: false,
            field,
            qr: None,
            clock: None,
            main: cx.focus_handle(),
            other: cx.focus_handle(),
            close: cx.focus_handle(),
            back: None,
            _subscriptions: subscriptions,
        }
    }

    pub fn open(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.back = window.focused(cx);
        self.presence.set(true);
        self.start(window, cx);
    }

    fn start(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.is_typing = false;
        self.is_wrong = false;
        self.field.update(cx, |field, cx| field.set_text("", cx));
        self.devices.update(cx, |devices, cx| devices.open_pairing(cx));
        window.focus(&self.close, cx);
        cx.notify();
    }

    fn close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.presence.set(false);
        self.clock = None;
        self.qr = None;
        self.devices.update(cx, |devices, cx| devices.close_pairing(cx));
        if let Some(back) = self.back.take() {
            window.focus(&back, cx);
        }
        cx.notify();
    }

    fn show_typing(&mut self, is_typing: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.is_typing = is_typing;
        let focus = if is_typing { self.field.focus_handle(cx) } else { self.close.clone() };
        window.focus(&focus, cx);
        cx.notify();
    }

    fn enter(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let text = self.field.read(cx).text().clone();
        if text.trim().is_empty() {
            return;
        }
        self.is_wrong = !self.devices.update(cx, |devices, cx| devices.enter_code(&text, cx));
        if !self.is_wrong {
            window.focus(&self.close, cx);
        }
        cx.notify();
    }

    fn agree(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.devices.update(cx, |devices, cx| devices.agree(cx));
        window.focus(&self.close, cx);
    }

    fn on_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let field = self.field.focus_handle(cx);
        let stops: Vec<_> = match self.devices.read(cx).stage() {
            Stage::Open(_) if self.is_typing => vec![&field, &self.main, &self.other, &self.close],
            Stage::Open(_) => vec![&self.other, &self.close],
            Stage::Confirm { .. } | Stage::Compare { .. } | Stage::Failed(_) => vec![&self.close, &self.main],
            _ => vec![&self.close],
        };
        match frame_key(event, &stops, window, cx) {
            Some(FrameKey::Close) => self.close(window, cx),
            Some(FrameKey::Moved) => {}
            None if event.keystroke.key == "enter" && field.is_focused(window) => self.enter(window, cx),
            None => return,
        }
        cx.stop_propagation();
    }

    // Counts down once a second while there is something to count.
    fn follow_clock(&mut self, has_code: bool, cx: &mut Context<Self>) {
        if !has_code {
            self.clock = None;
        } else if self.clock.is_none() {
            self.clock = Some(cx.spawn(async move |this, cx| {
                while this.update(cx, |_, cx| cx.notify()).is_ok() {
                    cx.background_executor().timer(SECOND).await;
                }
            }));
        }
    }

    fn picture(&mut self, address: String) -> Option<Qr> {
        if self.qr.as_ref().is_none_or(|(shown, _)| *shown != address) {
            self.qr = Qr::new(&address).map(|qr| (address, qr));
        }
        self.qr.as_ref().map(|(_, qr)| qr.clone())
    }

    fn render_code(offer: &Offer, picture: Option<Qr>, theme: &Theme, cx: &Context<Self>) -> Div {
        let column = div().w(px(QR)).flex_none().flex().flex_col().gap_3();
        let below = match offer.code.as_ref().map(|code| code.left().as_secs()) {
            Some(left) => div().text_size(px(12.0)).text_color(theme.text_secondary).child(format!(
                "Works once, for {}:{:02}",
                left / 60,
                left % 60
            )),
            None => div().child("This code is too old."),
        };
        let renew = pill("new-code", theme).child("New code").on_click(cx.listener(|this, _, _, cx| {
            this.devices.update(cx, |devices, cx| devices.open_pairing(cx));
        }));
        let picture = match picture {
            Some(picture) => picture.view(QR),
            None => div().size(px(QR)).flex().items_center().justify_center().rounded(px(12.0)).bg(theme.chip),
        };
        let picture = if offer.code.is_none() { picture.child(renew) } else { picture };
        column
            .child(title("A phone"))
            .child(picture)
            .child(div().child("On your phone: You, the gear, \"Your computers\". Type a code there."))
            .child(below)
    }

    fn render_nearby(offer: &Offer, theme: &Theme, cx: &Context<Self>) -> Div {
        let name = offer.own_name.clone();
        let found = offer.nearby.iter().enumerate().map(|(index, nearby)| {
            let (id, hover) = (nearby.id, theme.chip);
            focusable(("nearby", index), theme)
                .h(px(44.0))
                .flex_none()
                .px_3()
                .flex()
                .items_center()
                .gap_3()
                .rounded(px(8.0))
                .hover(move |style| style.bg(hover))
                .child(Icon::Devices.view(24.0, theme.text))
                .child(div().min_w_0().truncate().child(nearby.name.to_string()))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.devices.update(cx, |devices, cx| devices.pair_with(id, cx));
                }))
        });
        let list = div().id("nearby-list").h(px(LIST)).flex().flex_col().overflow_y_scroll();
        let list = match (offer.is_searching, offer.nearby.is_empty()) {
            (false, _) => list.child(
                div()
                    .text_color(theme.text_secondary)
                    .child("Devices can't find each other on this network. Type a code instead."),
            ),
            (true, true) => list.child(
                div()
                    .flex()
                    .items_center()
                    .gap_3()
                    .text_color(theme.text_secondary)
                    .child(spinner(theme))
                    .child("Looking for devices"),
            ),
            (true, false) => list.children(found),
        };
        div()
            .flex_1()
            .min_w_0()
            .flex()
            .flex_col()
            .gap_3()
            .child(title("Another computer"))
            .child(div().child("Open this window there too, on the same network. Then click its name here."))
            .child(list)
            .when(!name.is_empty() && offer.is_searching, |column| {
                column.child(
                    div()
                        .text_size(px(12.0))
                        .text_color(theme.text_secondary)
                        .child(format!("It sees this computer as \u{201c}{name}\u{201d}.")),
                )
            })
    }

    fn render_offer(&self, offer: &Offer, picture: Option<Qr>, theme: &Theme, cx: &Context<Self>) -> Div {
        let link = theme.link;
        div()
            .pt_4()
            .flex()
            .flex_col()
            .gap_4()
            .child(
                div()
                    .flex()
                    .gap_8()
                    .child(Self::render_code(offer, picture, theme, cx))
                    .child(Self::render_nearby(offer, theme, cx)),
            )
            .child(
                div()
                    .text_size(px(12.0))
                    .text_color(theme.text_secondary)
                    .child("If you're asked whether FerrisTube may use your network, allow it."),
            )
            .child(
                div().flex().child(
                    focusable("type-a-code", theme)
                        .track_focus(&self.other)
                        .rounded(px(4.0))
                        .text_color(link)
                        .hover(|style| style.underline())
                        .child("Type a code")
                        .on_click(cx.listener(|this, _, window, cx| this.show_typing(true, window, cx))),
                ),
            )
    }

    fn render_typing(&self, offer: &Offer, theme: &Theme, window: &Window, cx: &Context<Self>) -> Div {
        let focus = self.field.focus_handle(cx);
        let border = if focus.is_focused(window) { theme.link } else { theme.outline };
        let own = match &offer.code {
            Some(code) => {
                let left = code.left().as_secs();
                let text = SharedString::from(code.code.typed());
                let copied = text.clone();
                div()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_3()
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .text_size(px(16.0))
                                    .font_weight(FontWeight::MEDIUM)
                                    .child(text),
                            )
                            .child(pill("copy-code", theme).track_focus(&self.other).child("Copy").on_click(
                                cx.listener(move |_, _, _, cx| {
                                    cx.write_to_clipboard(ClipboardItem::new_string(copied.to_string()));
                                    cx.emit(PageEvent::Notice("Code copied".into()));
                                }),
                            )),
                    )
                    .child(div().text_size(px(12.0)).text_color(theme.text_secondary).child(format!(
                        "Works once, for {}:{:02}",
                        left / 60,
                        left % 60
                    )))
            }
            None => div().flex().items_center().gap_3().child(div().flex_1().child("This code is too old.")).child(
                pill("new-code", theme).track_focus(&self.other).child("New code").on_click(cx.listener(
                    |this, _, _, cx| {
                        this.devices.update(cx, |devices, cx| devices.open_pairing(cx));
                    },
                )),
            ),
        };
        let field = div()
            .flex_1()
            .min_w_0()
            .h(px(40.0))
            .px_4()
            .flex()
            .items_center()
            .rounded_full()
            .border_1()
            .border_color(border)
            .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                window.focus(&focus, cx);
                window.prevent_default();
            })
            .child(div().flex_1().min_w_0().h_full().child(self.field.clone()));
        let connect = pill("enter-code", theme)
            .track_focus(&self.main)
            .child("Connect")
            .on_click(cx.listener(|this, _, window, cx| this.enter(window, cx)));
        div()
            .pt_4()
            .flex()
            .flex_col()
            .gap_4()
            .child(title("Type the code of the other device here"))
            .child(div().flex().items_center().gap_3().child(field).child(connect))
            .when(self.is_wrong, |page| page.child("That isn't a code from FerrisTube. Check it for a wrong letter."))
            .child(title("Or type this one there"))
            .child(own)
    }

    fn button(
        &self,
        id: &'static str,
        label: impl Into<SharedString>,
        focus: &FocusHandle,
        theme: &Theme,
    ) -> Stateful<Div> {
        dialog_button(id, label, theme).track_focus(focus)
    }
}

impl Render for PairingWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(look) = self.presence.look(cx) else { return Empty.into_any_element() };
        let devices = self.devices.clone();
        let code = match devices.read(cx).stage() {
            Stage::Open(offer) => offer.code.as_ref().map(|code| code.code.address()),
            _ => None,
        };
        self.follow_clock(code.is_some(), cx);
        let picture = code.and_then(|address| self.picture(address));
        let theme = cx.global::<Theme>();
        let devices = devices.read(cx);
        let close = |label: SharedString| {
            self.button("close-pairing", label, &self.close, theme)
                .on_click(cx.listener(|this, _, window, cx| this.close(window, cx)))
        };
        let agree = |label| {
            self.button("agree", label, &self.main, theme)
                .text_color(theme.link)
                .on_click(cx.listener(|this, _, window, cx| this.agree(window, cx)))
        };
        let says = |text: SharedString| div().pt_2().text_color(theme.text_secondary).child(text);
        let waits = |text: SharedString| {
            div().pt_4().flex().items_center().gap_3().child(spinner(theme)).child(div().min_w_0().child(text))
        };
        let (title, body, buttons): (SharedString, Div, Vec<_>) = match devices.stage() {
            Stage::Open(offer) if self.is_typing => {
                let back = dialog_button("pairing-back", "Back", theme)
                    .on_click(cx.listener(|this, _, window, cx| this.show_typing(false, window, cx)));
                (
                    "Pair a device".into(),
                    self.render_typing(offer, theme, window, cx),
                    vec![back, close(word(Word::Close, cx))],
                )
            }
            Stage::Open(offer) => (
                "Pair a device".into(),
                self.render_offer(offer, picture, theme, cx),
                vec![close(word(Word::Close, cx))],
            ),
            Stage::Closed | Stage::Calling => {
                ("Pair a device".into(), waits("Connecting".into()), vec![close(word(Word::Cancel, cx))])
            }
            Stage::Confirm { name } => (
                format!("Pair with {}?", shown_name(name, cx)).into(),
                says("It can control what plays here then. It never sees your account.".into()),
                vec![close("No".into()), agree("Yes")],
            ),
            Stage::Compare { name, number } => (
                format!("Do both devices show {number}?").into(),
                says(format!("Look at \u{201c}{name}\u{201d}. If its number is different, say no.").into()),
                vec![close("No".into()), agree("Yes, they match")],
            ),
            Stage::Await { name } => (
                "Pair a device".into(),
                waits(match name {
                    Some(name) => format!("Now say yes on {}", shown_name(name, cx)).into(),
                    None => "Now say yes on the other device too".into(),
                }),
                vec![close(word(Word::Cancel, cx))],
            ),
            Stage::Paired { name } => (
                format!("Paired with {}", shown_name(name, cx)).into(),
                says("You find it in Settings, under Devices.".into()),
                vec![close("Done".into())],
            ),
            Stage::Failed(text) => {
                let again = self
                    .button("pair-again", "Try again", &self.main, theme)
                    .text_color(theme.link)
                    .on_click(cx.listener(|this, _, window, cx| this.start(window, cx)));
                ("The devices aren't paired".into(), says(text.clone()), vec![close(word(Word::Close, cx)), again])
            }
        };
        let is_wide = matches!(devices.stage(), Stage::Open(_)) && !self.is_typing;
        let dialog =
            Dialog { look, width: if is_wide { WIDE } else { NARROW }, title, body: body.into_any_element(), buttons };
        let this = cx.weak_entity();
        // A click beside it would throw a code away that somebody is typing.
        let dialog = dialog.view(theme, window, move |window, cx| {
            let _ = this.update(cx, |this, cx| window.focus(&this.close, cx));
        });
        div().on_key_down(cx.listener(Self::on_key)).child(dialog).into_any_element()
    }
}

fn title(text: &'static str) -> Div {
    div().text_size(px(16.0)).line_height(px(22.0)).font_weight(FontWeight::MEDIUM).child(text)
}

use std::rc::Rc;

use ferristube_backend::devices::last_seen;
use ferristube_backend::{Word, word};
use ferristube_link::{Device, DeviceId, Nearby};
use ferristube_ui::icons::Icon;
use ferristube_ui::text_input::{Edited, TextInput};
use ferristube_ui::theme::Theme;
use gpui::prelude::*;
use gpui::{
    AnyElement, App, Autocapitalize, Context, Div, ElementId, Entity, EventEmitter, FontWeight, KeyBinding, Role,
    ScrollHandle, SharedString, Stateful, Subscription, TextInputAction, TextInputConfiguration, Window, actions, div,
    px,
};

use super::permission::{NEEDS_NETWORK, OPEN_SETTINGS, open_settings};
use super::words::state;
use super::{Computers, Help, Pairing, is_connected};
use crate::destination::PageEvent;
use crate::field::menu_area;
use crate::letters::{Grows, around};
use crate::press::Touchable;
use crate::sheet::{Entry, Menu};
use crate::soon::wide_button;
use crate::top_bar::{icon_button, title_bar};
use crate::wide::{READ, margin, page_insets};

const SIDE: f32 = 16.0;
const FIELD: f32 = 44.0;
const CONTEXT: &str = "PairingCode";
// The small player mustn't cover the last button for good.
const LAST_SPACE: f32 = 140.0;

actions!(phone_computers, [Connect]);

pub fn bind_keys(cx: &mut App) {
    cx.bind_keys([KeyBinding::new("enter", Connect, Some(CONTEXT))]);
}

// The person's computers: signing in with one, adding one, and removing one.
pub struct ComputersPage {
    computers: Entity<Computers>,
    field: Entity<TextInput>,
    is_wrong: bool,
    scroll: ScrollHandle,
    _subscriptions: [Subscription; 2],
}

impl EventEmitter<PageEvent> for ComputersPage {}

impl ComputersPage {
    pub fn new(computers: Entity<Computers>, cx: &mut Context<Self>) -> Self {
        let keyboard = TextInputConfiguration {
            autocorrect: false,
            suggestions: false,
            autocapitalize: Autocapitalize::Characters,
            input_action: TextInputAction::Done,
        };
        let field = cx.new(|cx| TextInput::new("Code", cx).with_keyboard(keyboard));
        let subscriptions = [
            cx.observe(&computers, |_, _, cx| cx.notify()),
            cx.subscribe(&field, |this, _, _: &Edited, cx| {
                this.is_wrong = false;
                cx.notify();
            }),
        ];
        computers.update(cx, |computers, _| {
            computers.look_around();
            computers.look_for_all();
        });
        cx.on_release(|this, cx| this.computers.update(cx, |computers, cx| computers.stop_pairing(cx))).detach();
        Self { computers, field, is_wrong: false, scroll: ScrollHandle::new(), _subscriptions: subscriptions }
    }

    // One step within the page. Returns whether there was one.
    pub fn has_step(&self, cx: &App) -> bool {
        let computers = self.computers.read(cx);
        computers.help != Help::None || computers.pairing != Pairing::None
    }

    pub fn go_back(&mut self, cx: &mut Context<Self>) -> bool {
        self.computers.update(cx, |computers, cx| {
            // The session is here already, and only YouTube's answer is missing.
            if computers.help == Help::Checking {
                return true;
            }
            let had_any = computers.help != Help::None || computers.pairing != Pairing::None;
            computers.stop(cx);
            computers.stop_pairing(cx);
            computers.look_around();
            had_any
        })
    }

    fn connect(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let text = self.field.read(cx).text().clone();
        if text.trim().is_empty() {
            return;
        }
        self.is_wrong = !self.computers.update(cx, |computers, cx| computers.enter_code(&text, cx));
        if !self.is_wrong {
            window.blur(cx);
            self.field.update(cx, |field, cx| field.set_text("", cx));
        }
        cx.notify();
    }

    fn offer(&self, device: &Device, cx: &mut Context<Self>) {
        let (computers, id) = (self.computers.clone(), device.id);
        let remove = move |_: &mut Window, cx: &mut App| computers.update(cx, |computers, _| computers.remove(id));
        cx.emit(PageEvent::Menu(Menu {
            title: Some(device.name.to_string().into()),
            entries: vec![Entry::new(Icon::Delete, "Remove", Rc::new(remove))],
            ..Menu::default()
        }));
    }

    fn step(
        &self,
        id: &'static str,
        label: impl Into<SharedString>,
        theme: &Theme,
        act: Act,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        wide_button(id, label, theme).on_click(cx.listener(move |this, _, _, cx| {
            this.computers.update(cx, act);
        }))
    }

    fn render_help(&self, help: &Help, theme: &Theme, cx: &Context<Self>) -> Option<Div> {
        let name = self.computers.read(cx).helper_name();
        let stop: Act = |computers, cx| computers.stop(cx);
        let cancel = |label: SharedString| {
            quiet_button("stop-help", label, theme).on_click(cx.listener(move |this, _, _, cx| {
                this.computers.update(cx, stop);
            }))
        };
        let ask =
            |title: String, number: Option<&SharedString>, buttons| (title.into(), None, number.cloned(), buttons);
        let (title, text, number, buttons): (SharedString, Option<&'static str>, _, Vec<_>) = match help {
            Help::None => return None,
            Help::Asking => ask(format!("Asking {name}"), None, vec![cancel(word(Word::Cancel, cx))]),
            Help::Compare(number) => {
                let yes = self.step("same-number", "Yes", theme, |computers, cx| computers.agree(cx), cx);
                ask(format!("Does {name} show this code?"), Some(number), vec![yes, cancel("No".into())])
            }
            Help::Await(number) => {
                ask(format!("Now say yes on {name}"), Some(number), vec![cancel(word(Word::Cancel, cx))])
            }
            Help::Waiting => (
                format!("Sign in on {name}").into(),
                Some("Keep this open"),
                None,
                vec![cancel(word(Word::Cancel, cx))],
            ),
            Help::Checking => ask("Signing in...".into(), None, Vec::new()),
            Help::Ended(text) => ask(text.to_string(), None, vec![self.step("done", "OK", theme, stop, cx)]),
        };
        Some(state_page(title, text, number, buttons, theme))
    }

    fn render_pairing(&self, pairing: &Pairing, theme: &Theme, cx: &Context<Self>) -> Option<Div> {
        let stop: Act = |computers, cx| {
            computers.stop_pairing(cx);
            computers.look_around();
        };
        let (title, label): (SharedString, _) = match pairing {
            Pairing::None => return None,
            Pairing::Compare { name, number } => {
                let yes = self.step("same-number", "Yes", theme, |it, cx| it.answer_pairing(true, cx), cx);
                let no = quiet_button("other-number", "No", theme).on_click(cx.listener(|this, _, _, cx| {
                    this.computers.update(cx, |computers, cx| computers.answer_pairing(false, cx));
                }));
                let title = format!("Does {name} show this code?").into();
                return Some(state_page(title, None, Some(number.clone()), vec![yes, no], theme));
            }
            Pairing::Calling => ("Connecting...".into(), word(Word::Cancel, cx)),
            Pairing::Await(name) => (format!("Now say yes on {name}").into(), word(Word::Cancel, cx)),
            Pairing::Failed(text) => (text.clone(), "OK".into()),
        };
        Some(state_page(title, None, None, vec![self.step("stop-pairing", label, theme, stop, cx)], theme))
    }

    fn render_computer(&self, index: usize, device: &Device, theme: &Theme, cx: &Context<Self>) -> impl IntoElement {
        let (id, asked) = (device.id, device.clone());
        let ask = is_connected(device).then(|| {
            quiet_button(("sign-in-with", index), word(Word::SignIn, cx), theme)
                .on_click(cx.listener(move |this, _, _, cx| this.ask(id, cx)))
        });
        let remove = last_seen(device).map(|_| {
            quiet_button(("remove-computer", index), "Remove", theme).on_click(cx.listener(move |this, _, _, cx| {
                this.computers.update(cx, |computers, _| computers.remove(id));
            }))
        });
        let more = icon_button("computer-more", Icon::More, "More", 20.0, theme)
            .on_click(cx.listener(move |this, _, _, cx| this.offer(&asked, cx)));
        div()
            .id(("computer", index))
            .w_full()
            .min_h(px(64.0))
            .pl(px(SIDE))
            .flex()
            .items_center()
            .gap_3()
            .child(Icon::Devices.view(24.0, theme.text))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(div().truncate().text_size(px(16.0)).child(device.name.to_string()))
                    .child(small(state(device), theme)),
            )
            .children(ask)
            .children(remove)
            .child(more)
    }

    // A computer goes by a made-up name until it's paired, which its own window shows as well.
    fn render_nearby(&self, index: usize, nearby: &Nearby, theme: &Theme, cx: &Context<Self>) -> impl IntoElement {
        let (id, name) = (nearby.id, SharedString::from(nearby.name.to_string()));
        div()
            .id(("nearby", index))
            .role(Role::Button)
            .aria_label(format!("Pair with {name}"))
            .w_full()
            .tall(56.0)
            .px(px(SIDE))
            .flex()
            .items_center()
            .gap_3()
            .ripples(theme)
            .on_click(cx.listener(move |this, _, window, cx| {
                window.blur(cx);
                this.computers.update(cx, |computers, cx| computers.pair_with(id, cx));
            }))
            .child(Icon::Devices.view(24.0, theme.text))
            .child(div().flex_1().min_w_0().truncate().text_size(px(16.0)).child(name))
            .child(Icon::Add.view(24.0, theme.text))
    }

    fn ask(&self, device: DeviceId, cx: &mut Context<Self>) {
        self.computers.update(cx, |computers, cx| computers.ask(device, cx));
    }

    fn render_list(&self, theme: &Theme, cx: &Context<Self>) -> Div {
        let computers = self.computers.read(cx);
        let words = |text: &'static str| {
            div().px(px(SIDE)).text_size(px(14.0)).line_height(px(20.0)).text_color(theme.text_secondary).child(text)
        };
        let page = div().w_full().flex().flex_col().pb(px(LAST_SPACE));
        if computers.is_damaged {
            let again = self.step("start-over", "Start over", theme, |computers, cx| computers.start_over(cx), cx);
            return page
                .gap_4()
                .child(words("Your computers can't be read."))
                .child(div().px(px(SIDE)).flex().child(again));
        }
        let rows =
            computers.all().iter().enumerate().map(|(index, device)| self.render_computer(index, device, theme, cx));
        let nearby = computers.nearby().iter().enumerate();
        let nearby: Vec<_> = nearby.map(|(index, nearby)| self.render_nearby(index, nearby, theme, cx)).collect();
        let field = div()
            .key_context(CONTEXT)
            .on_action(cx.listener(|this, _: &Connect, window, cx| this.connect(window, cx)))
            .mx(px(SIDE))
            .h(px(around(FIELD, 16.0)))
            .px_4()
            .rounded_full()
            .bg(theme.chip)
            .text_size(px(16.0))
            .child(div().relative().size_full().child(self.field.clone()).child(menu_area(self.field.clone())));
        let connect =
            wide_button("connect", "Pair", theme).on_click(cx.listener(|this, _, window, cx| this.connect(window, cx)));
        let refused = computers.is_refused().then(|| {
            let button = wide_button("allow-network", OPEN_SETTINGS, theme).on_click(|_, _, cx| open_settings(cx));
            div().pt_4().child(words(NEEDS_NETWORK)).child(div().px(px(SIDE)).pt_4().flex().child(button))
        });
        page.children(refused)
            .children(rows)
            .child(heading("Pair a computer"))
            .child(words(
                "On your computer, open Settings, Devices, \"Pair a device\". Tap its name here once it shows up.",
            ))
            .child(div().h_2())
            .children(nearby)
            .child(div().h_4())
            .child(words("Or press \"Type a code\" there, and enter it here."))
            .child(div().h_2())
            .child(field)
            .when(self.is_wrong, |page| page.child(div().h_2()).child(words("This code is wrong.")))
            .child(div().px(px(SIDE)).pt_4().flex().child(connect))
    }
}

type Act = fn(&mut Computers, &mut Context<Computers>);

fn heading(text: &'static str) -> Div {
    div().px(px(SIDE)).pt_6().pb_2().text_size(px(18.0)).line_height(px(24.0)).font_weight(FontWeight::BOLD).child(text)
}

fn small(text: impl IntoElement, theme: &Theme) -> Div {
    div().text_size(px(12.0)).line_height(px(16.0)).text_color(theme.text_secondary).child(text)
}

fn quiet_button(id: impl Into<ElementId>, label: impl Into<SharedString>, theme: &Theme) -> Stateful<Div> {
    let label = label.into();
    div()
        .id(id)
        .role(Role::Button)
        .aria_label(label.clone())
        .flex_none()
        .tall(40.0)
        .px(px(20.0))
        .flex()
        .items_center()
        .rounded_full()
        .bg(theme.chip)
        .text_size(px(14.0))
        .font_weight(FontWeight::MEDIUM)
        .lights_up(theme)
        .child(label)
}

fn state_page(
    title: SharedString,
    text: Option<&'static str>,
    number: Option<SharedString>,
    buttons: Vec<Stateful<Div>>,
    theme: &Theme,
) -> Div {
    div()
        .size_full()
        .px_8()
        .pb(px(LAST_SPACE))
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap_4()
        .text_center()
        .child(div().w_full().text_size(px(20.0)).line_height(px(26.0)).font_weight(FontWeight::BOLD).child(title))
        .children(number.map(|number| {
            div().text_size(px(40.0)).line_height(px(48.0)).font_weight(FontWeight::MEDIUM).child(number)
        }))
        .children(
            text.map(|text| {
                div().text_size(px(14.0)).line_height(px(20.0)).text_color(theme.text_secondary).child(text)
            }),
        )
        .children(buttons)
}

impl Render for ComputersPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let safe = page_insets(window);
        let theme = cx.global::<Theme>().clone();
        let leaver = cx.weak_entity();
        let bar = title_bar("Your computers".into(), &theme, move |_, cx| {
            let _ = leaver.update(cx, |this, cx| {
                if !this.go_back(cx) {
                    cx.emit(PageEvent::Leave);
                }
            });
        });
        let computers = self.computers.read(cx);
        let (help, pairing) = (computers.help.clone(), computers.pairing.clone());
        let now = self.render_help(&help, &theme, cx).or_else(|| self.render_pairing(&pairing, &theme, cx));
        let body: AnyElement = match now {
            Some(now) => now.into_any_element(),
            None => div()
                .id("computers")
                .size_full()
                .overflow_y_scroll()
                .restrict_scroll_to_axis()
                .track_scroll(&self.scroll)
                .child(div().w_full().px(margin(READ, window)).child(self.render_list(&theme, cx)))
                .into_any_element(),
        };
        div()
            .size_full()
            .pt(safe.top)
            .pl(safe.left)
            .pr(safe.right)
            .pb((window.keyboard().bottom - safe.bottom).max(px(0.0)))
            .flex()
            .flex_col()
            .bg(theme.background)
            .child(bar)
            .child(div().flex_1().min_h_0().w_full().child(body))
    }
}

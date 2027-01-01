use std::time::Duration;

use ferristube_backend::{Word, word};
use ferristube_streamer::Cover;
use gpui::prelude::*;
use gpui::{
    Context, Div, Empty, Entity, FocusHandle, FontWeight, KeyDownEvent, SharedString, Stateful, Subscription, Task,
    Window, div, px,
};

use super::Devices;
use super::help::HelpStage;
use crate::cards::spinner;
use crate::dialog::{Dialog, FrameKey, dialog_button, frame_key};
use crate::motion::Presence;
use crate::streamer::covers;
use crate::theme::Theme;

const WIDTH: f32 = 440.0;
// It comes up while somebody does something else, and a click or a key that was meant for that must not agree.
const UNREADY: Duration = Duration::from_secs(1);

// Asks before this computer signs in for another device, and says how it goes.
pub struct HelpWindow {
    devices: Entity<Devices>,
    presence: Presence,
    close: FocusHandle,
    main: FocusHandle,
    // What had the focus before.
    back: Option<FocusHandle>,
    ready: Option<Task<()>>,
    _devices: Subscription,
}

impl HelpWindow {
    pub fn new(cx: &mut Context<Self>) -> Self {
        let devices = Devices::of(cx);
        Self {
            _devices: cx.observe(&devices, |_, _, cx| cx.notify()),
            devices,
            presence: Presence::hidden(),
            close: cx.focus_handle(),
            main: cx.focus_handle(),
            back: None,
            ready: None,
        }
    }

    pub fn open(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.presence.is_shown() {
            self.back = window.focused(cx);
        }
        self.presence.set(true);
        // Enter says no.
        window.focus(&self.close, cx);
        self.ready = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(UNREADY).await;
            let _ = this.update(cx, |_, cx| cx.notify());
        }));
        cx.notify();
    }

    fn close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.presence.set(false);
        self.devices.update(cx, |devices, cx| devices.stop_help(cx));
        if let Some(back) = self.back.take() {
            window.focus(&back, cx);
        }
        cx.notify();
    }

    fn agree(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.devices.update(cx, |devices, cx| devices.agree_to_help(cx));
        window.focus(&self.close, cx);
    }

    fn on_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let has_main = matches!(self.devices.read(cx).help().stage, HelpStage::Asked { .. } | HelpStage::SigningIn);
        let stops: &[&FocusHandle] = if has_main { &[&self.close, &self.main] } else { &[&self.close] };
        match frame_key(event, stops, window, cx) {
            Some(FrameKey::Close) => self.close(window, cx),
            Some(FrameKey::Moved) => {}
            None => return,
        }
        cx.stop_propagation();
    }

    fn button(id: &'static str, label: impl Into<SharedString>, focus: &FocusHandle, theme: &Theme) -> Stateful<Div> {
        dialog_button(id, label, theme).track_focus(focus)
    }
}

impl Render for HelpWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(look) = self.presence.look(cx) else { return Empty.into_any_element() };
        let theme = cx.global::<Theme>();
        let devices = self.devices.read(cx);
        let (name, help) = (devices.helped_name(cx), devices.help());
        let close = |label: SharedString| {
            Self::button("close-help", label, &self.close, theme)
                .on_click(cx.listener(|this, _, window, cx| this.close(window, cx)))
        };
        let words = |text: SharedString| div().text_color(theme.text_secondary).child(text);
        let waits = |text: SharedString| {
            div().flex().items_center().gap_3().child(spinner(theme)).child(div().min_w_0().child(text))
        };
        let digits = |number: &SharedString| {
            div()
                .py_2()
                .text_center()
                .text_size(px(36.0))
                .line_height(px(44.0))
                .font_weight(FontWeight::MEDIUM)
                .child(number.clone())
        };
        let page = div().pt_2().flex().flex_col().gap_3();
        let title: SharedString = format!("Sign in on {name}?").into();
        let (title, body, buttons): (SharedString, Div, Vec<_>) = match &help.stage {
            HelpStage::Closed => return Empty.into_any_element(),
            HelpStage::Asked { number, since } => {
                let is_ready = since.elapsed() >= UNREADY;
                let agree = Self::button("agree-to-help", "Yes", &self.main, theme)
                    .text_color(theme.link)
                    .when(!is_ready, |button| button.opacity(0.4))
                    .when(is_ready, |button| {
                        button.on_click(cx.listener(|this, _, window, cx| this.agree(window, cx)))
                    });
                // It doesn't cover the browser.
                let streams = covers(Cover::Account, cx).then(|| words("Stop your stream first.".into()));
                let compare = words("Only if it shows the same number.".into());
                (title, page.child(digits(number)).child(compare).children(streams), vec![close("No".into()), agree])
            }
            HelpStage::Await { number } => (
                format!("Now say yes on {name}").into(),
                page.child(digits(number)),
                vec![close(word(Word::Cancel, cx))],
            ),
            HelpStage::SigningIn => {
                let done = Self::button("finish-help", "I'm signed in", &self.main, theme)
                    .on_click(cx.listener(|this, _, _, cx| this.devices.read(cx).finish_help()));
                let title = format!("Sign in to Google in {}", help.browser()).into();
                (title, page, vec![close(word(Word::Cancel, cx)), done])
            }
            HelpStage::HandingOver => {
                (title, page.child(waits("One moment...".into())), vec![close(word(Word::Cancel, cx))])
            }
            HelpStage::Done { is_accepted: true } => {
                (format!("{name} is signed in").into(), page, vec![close("Done".into())])
            }
            HelpStage::Done { is_accepted: false } => {
                let text = "YouTube said no. Try again.";
                (
                    format!("{name} isn't signed in").into(),
                    page.child(words(text.into())),
                    vec![close(word(Word::Close, cx))],
                )
            }
            HelpStage::Ended(text) => (
                format!("{name} isn't signed in").into(),
                page.child(words(text.clone())),
                vec![close(word(Word::Close, cx))],
            ),
        };
        let dialog = Dialog { look, width: WIDTH, title, body: body.into_any_element(), buttons };
        let this = cx.weak_entity();
        // A click beside it can be meant for something else.
        let dialog = dialog.view(theme, window, move |window, cx| {
            let _ = this.update(cx, |this, cx| window.focus(&this.close, cx));
        });
        div().on_key_down(cx.listener(Self::on_key)).child(dialog).into_any_element()
    }
}

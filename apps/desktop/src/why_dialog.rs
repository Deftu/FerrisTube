use std::rc::Rc;

use ferristube_innertube::Reasons;
use gpui::prelude::*;
use gpui::{Context, Div, Empty, EventEmitter, FocusHandle, KeyDownEvent, Role, Stateful, Window, div, px};

use crate::card_state::{CardDeed, CardState};
use crate::context_menu::Action;
use crate::dialog::{Dialog, FrameKey, dialog_button, frame_key};
use crate::form::focusable;
use crate::icons::Icon;
use crate::motion::Presence;
use crate::navigation::PageEvent;
use crate::theme::Theme;

const WIDTH: f32 = 400.0;

// Asks why a video isn't interesting.
pub struct WhyDialog {
    presence: Presence,
    card: Option<Rc<CardState>>,
    reasons: Option<Rc<Reasons>>,
    options: Vec<(bool, FocusHandle)>,
    cancel: FocusHandle,
    send: FocusHandle,
    // What had the focus before.
    back: Option<FocusHandle>,
    wants_focus: bool,
}

impl EventEmitter<PageEvent> for WhyDialog {}

impl WhyDialog {
    pub fn new(cx: &mut Context<Self>) -> Self {
        Self {
            presence: Presence::hidden(),
            card: None,
            reasons: None,
            options: Vec::new(),
            cancel: cx.focus_handle(),
            send: cx.focus_handle(),
            back: None,
            wants_focus: false,
        }
    }

    pub fn open(&mut self, card: Rc<CardState>, reasons: Rc<Reasons>, cx: &mut Context<Self>) {
        self.options = reasons.options.iter().map(|_| (false, cx.focus_handle())).collect();
        self.card = Some(card);
        self.reasons = Some(reasons);
        self.presence.set(true);
        self.wants_focus = true;
        cx.notify();
    }

    // For when someone else is signed in.
    pub fn drop_question(&mut self, cx: &mut Context<Self>) {
        self.card = None;
        self.wants_focus = false;
        self.presence.set(false);
        cx.notify();
    }

    fn close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.drop_question(cx);
        if let Some(back) = self.back.take() {
            window.focus(&back, cx);
        }
    }

    fn send(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let chosen: Rc<[usize]> =
            self.options.iter().enumerate().filter(|(_, (is_on, _))| *is_on).map(|(index, _)| index).collect();
        if chosen.is_empty() {
            return;
        }
        if let Some(card) = self.card.take() {
            // The button that opened this is gone after the answer.
            self.back = Some(card.focus(cx).clone());
            cx.emit(PageEvent::Act(Action::Card(card, CardDeed::SendReasons(chosen))));
        }
        self.close(window, cx);
    }

    fn on_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let mut stops: Vec<_> = self.options.iter().map(|(_, focus)| focus).collect();
        stops.push(&self.cancel);
        if self.has_chosen() {
            stops.push(&self.send);
        }
        match frame_key(event, &stops, window, cx) {
            Some(FrameKey::Close) => self.close(window, cx),
            Some(FrameKey::Moved) => {}
            None => return,
        }
        cx.stop_propagation();
    }

    fn has_chosen(&self) -> bool {
        self.options.iter().any(|(is_on, _)| *is_on)
    }

    fn render_option(&self, index: usize, label: String, theme: &Theme, cx: &Context<Self>) -> Option<Stateful<Div>> {
        let (is_on, focus) = self.options.get(index)?;
        let hover = theme.chip;
        let tick = div().size(px(18.0)).flex_none().rounded(px(2.0)).map(|tick| {
            if *is_on {
                tick.bg(theme.inverse).child(Icon::Check.view(18.0, theme.inverse_text))
            } else {
                tick.border_2().border_color(theme.text_secondary)
            }
        });
        Some(
            focusable(("why", index), theme)
                .role(Role::CheckBox)
                .track_focus(focus)
                .min_h(px(40.0))
                .py_2()
                .px_2()
                .flex()
                .items_center()
                .gap_4()
                .rounded(px(8.0))
                .hover(move |style| style.bg(hover))
                .child(tick)
                .child(div().min_w_0().child(label))
                .on_click(cx.listener(move |this, _, _, cx| {
                    if let Some((is_on, _)) = this.options.get_mut(index) {
                        *is_on = !*is_on;
                    }
                    cx.notify();
                })),
        )
    }
}

impl Render for WhyDialog {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some((look, reasons)) = self.presence.look(cx).zip(self.reasons.clone()) else {
            return Empty.into_any_element();
        };
        if self.wants_focus {
            self.wants_focus = false;
            self.back = window.focused(cx);
            cx.defer_in(window, |this, window, cx| {
                let first = this.options.first().map_or(&this.cancel, |(_, focus)| focus).clone();
                window.focus(&first, cx);
            });
        }
        let theme = cx.global::<Theme>();
        let options = reasons.options.iter().enumerate();
        let options = options.filter_map(|(index, reason)| self.render_option(index, reason.label.clone(), theme, cx));
        let label = |label: &Option<String>, other: &str| label.clone().unwrap_or_else(|| other.to_owned());
        let cancel = dialog_button("cancel", label(&reasons.cancel, "Cancel"), theme)
            .track_focus(&self.cancel)
            .on_click(cx.listener(|this, _, window, cx| this.close(window, cx)));
        let can_send = self.has_chosen();
        let send = dialog_button("send", label(&reasons.send, "Submit"), theme)
            .track_focus(&self.send)
            .map(|button| if can_send { button.text_color(theme.link) } else { button.opacity(0.5).cursor_default() })
            .on_click(cx.listener(|this, _, window, cx| this.send(window, cx)));
        let dialog = Dialog {
            look,
            width: WIDTH,
            title: reasons.title.clone().into(),
            body: div().pt_3().flex().flex_col().children(options).into_any_element(),
            buttons: vec![cancel, send],
        };
        let this = cx.weak_entity();
        let dialog = dialog.view(theme, window, move |window, cx| {
            let _ = this.update(cx, |this, cx| this.close(window, cx));
        });
        div().on_key_down(cx.listener(Self::on_key)).child(dialog).into_any_element()
    }
}

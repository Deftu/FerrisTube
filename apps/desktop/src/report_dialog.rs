use ferristube_account::Identity;
use ferristube_backend::{Word, theirs, word};
use ferristube_innertube::{EditFailure, ReportForm, ReportReason, ReportReasons};
use gpui::prelude::*;
use gpui::{
    AnyElement, Context, Div, Empty, FocusHandle, KeyDownEvent, Role, ScrollHandle, SharedString, Stateful, Task,
    Window, div, px,
};
use log::Level;

use crate::backend::{Backend, unless_offline};
use crate::cards::spinner;
use crate::dialog::{Dialog, FrameKey, dialog_button, frame_key};
use crate::form::focusable;
use crate::icons::Icon;
use crate::motion::Presence;
use crate::theme::Theme;

const WIDTH: f32 = 440.0;

// Asks what is wrong with a comment or a post, and tells YouTube.
pub struct ReportDialog {
    backend: Backend,
    presence: Presence,
    who: Option<Identity>,
    form: Option<ReportForm>,
    step: Step,
    load: Option<Task<()>>,
    options: Vec<FocusHandle>,
    chosen: Option<usize>,
    // Why the report didn't go out.
    problem: Option<SharedString>,
    cancel: FocusHandle,
    go_on: FocusHandle,
    scroll: ScrollHandle,
    // What had the focus before.
    back: Option<FocusHandle>,
    wants_focus: bool,
}

enum Step {
    Loading,
    Failed,
    // `narrowed` is the reason that these are part of.
    Choosing { form: ReportReasons, narrowed: Option<usize> },
    // The last look before it's sent.
    Checking { form: ReportReasons, narrowed: Option<usize>, reason: ReportReason },
    Done(SharedString),
}

impl ReportDialog {
    pub fn new(cx: &mut Context<Self>) -> Self {
        Self {
            backend: cx.global::<Backend>().clone(),
            presence: Presence::hidden(),
            who: None,
            form: None,
            step: Step::Loading,
            load: None,
            options: Vec::new(),
            chosen: None,
            problem: None,
            cancel: cx.focus_handle(),
            go_on: cx.focus_handle(),
            scroll: ScrollHandle::new(),
            back: None,
            wants_focus: false,
        }
    }

    pub fn open(&mut self, who: Identity, form: ReportForm, cx: &mut Context<Self>) {
        self.who = Some(who);
        self.form = Some(form);
        self.presence.set(true);
        self.wants_focus = true;
        self.load_reasons(cx);
    }

    // For when someone else is signed in.
    pub fn drop_report(&mut self, cx: &mut Context<Self>) {
        self.load = None;
        self.who = None;
        self.wants_focus = false;
        self.presence.set(false);
        cx.notify();
    }

    fn close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.drop_report(cx);
        if let Some(back) = self.back.take() {
            window.focus(&back, cx);
        }
    }

    fn load_reasons(&mut self, cx: &mut Context<Self>) {
        let Some((who, form)) = self.who.clone().zip(self.form.clone()) else { return };
        self.set_step(Step::Loading, cx);
        let youtube = self.backend.youtube.clone();
        let reasons = self.backend.run(async move { youtube.report_reasons(&who, &form).await });
        self.load = Some(cx.spawn(async move |this, cx| {
            let reasons = reasons.await;
            let _ = this.update(cx, |this, cx| {
                this.load = None;
                let step = match reasons {
                    Ok(form) => Step::Choosing { form, narrowed: None },
                    Err(error) => {
                        log::log!(
                            unless_offline(&error, Level::Warn),
                            "the reasons for a report didn't load: {error:#}"
                        );
                        Step::Failed
                    }
                };
                this.set_step(step, cx);
                this.wants_focus = this.presence.is_shown();
            });
        }));
    }

    fn set_step(&mut self, step: Step, cx: &mut Context<Self>) {
        self.step = step;
        self.chosen = None;
        self.problem = None;
        self.options = self.reasons().iter().map(|_| cx.focus_handle()).collect();
        self.scroll = ScrollHandle::new();
        cx.notify();
    }

    fn reasons(&self) -> &[ReportReason] {
        match &self.step {
            Step::Choosing { form, narrowed } => match narrowed.and_then(|index| form.reasons.get(index)) {
                Some(reason) => &reason.narrower,
                None => &form.reasons,
            },
            _ => &[],
        }
    }

    fn can_go_on(&self) -> bool {
        match &self.step {
            Step::Loading => false,
            Step::Choosing { .. } => self.chosen.is_some(),
            Step::Checking { .. } => self.load.is_none(),
            Step::Failed | Step::Done(_) => true,
        }
    }

    fn go_on(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.can_go_on() {
            return;
        }
        match &self.step {
            Step::Loading => {}
            Step::Failed => self.load_reasons(cx),
            Step::Done(_) => self.close(window, cx),
            Step::Checking { reason, .. } => {
                if let Some(action) = reason.action.clone() {
                    self.send(action, cx);
                }
            }
            Step::Choosing { form, narrowed } => {
                let Some(chosen) = self.chosen else { return };
                let Some(reason) = self.reasons().get(chosen).cloned() else { return };
                let form = form.clone();
                let step = if reason.narrower.is_empty() {
                    Step::Checking { form, narrowed: *narrowed, reason }
                } else {
                    Step::Choosing { form, narrowed: Some(chosen) }
                };
                self.set_step(step, cx);
                self.focus_first(window, cx);
            }
        }
    }

    // One step back, or out of the dialog.
    fn step_back(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let step = match &self.step {
            Step::Checking { form, narrowed, .. } if self.load.is_none() => {
                Step::Choosing { form: form.clone(), narrowed: *narrowed }
            }
            Step::Choosing { form, narrowed: Some(_) } => Step::Choosing { form: form.clone(), narrowed: None },
            _ => return self.close(window, cx),
        };
        self.set_step(step, cx);
        self.focus_first(window, cx);
    }

    fn send(&mut self, action: String, cx: &mut Context<Self>) {
        let Some(who) = self.who.clone() else { return };
        self.problem = None;
        let youtube = self.backend.youtube.clone();
        let sent = self.backend.run(async move { Ok(youtube.send_report(&who, &action).await) });
        self.load = Some(cx.spawn(async move |this, cx| {
            let answer = sent.await.unwrap_or_else(|error| Err(EditFailure::Unclear(error)));
            let _ = this.update(cx, |this, cx| {
                this.load = None;
                match answer {
                    Ok(said) => {
                        let said = said.unwrap_or_else(|| "Thanks for reporting. YouTube will look at it.".into());
                        this.set_step(Step::Done(said.into()), cx);
                        this.wants_focus = true;
                    }
                    Err(failure) => {
                        log::warn!("a report wasn't sent: {failure}");
                        let notice = match failure {
                            EditFailure::Refused(_) => "Your report wasn't sent. Try again.",
                            EditFailure::Unclear(_) => {
                                "YouTube didn't answer, so it's unclear whether it got your report."
                            }
                        };
                        this.problem = Some(notice.into());
                    }
                }
                cx.notify();
            });
        }));
        cx.notify();
    }

    fn focus_first(&self, window: &mut Window, cx: &mut Context<Self>) {
        let first = match &self.step {
            Step::Loading => &self.cancel,
            _ => self.options.first().unwrap_or(&self.go_on),
        };
        window.focus(first, cx);
    }

    fn on_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let now = self.options.iter().position(|option| option.is_focused(window));
        let next = match (event.keystroke.key.as_str(), now) {
            ("up", Some(now)) => now.checked_sub(1),
            ("down", Some(now)) => Some(now + 1),
            ("down", None) => Some(0),
            _ => None,
        };
        if let Some(option) = next.and_then(|next| self.options.get(next)) {
            window.focus(option, cx);
            cx.stop_propagation();
            return;
        }
        let mut stops: Vec<_> = self.options.iter().collect();
        if !matches!(self.step, Step::Done(_)) {
            stops.push(&self.cancel);
        }
        if self.can_go_on() {
            stops.push(&self.go_on);
        }
        match frame_key(event, &stops, window, cx) {
            Some(FrameKey::Close) => self.close(window, cx),
            Some(FrameKey::Moved) => {}
            None => return,
        }
        cx.stop_propagation();
    }

    fn render_option(&self, index: usize, reason: &ReportReason, theme: &Theme, cx: &Context<Self>) -> Stateful<Div> {
        let is_chosen = self.chosen == Some(index);
        let (hover, color) = (theme.chip, if is_chosen { theme.text } else { theme.text_secondary });
        let ring = div()
            .size(px(20.0))
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .rounded_full()
            .border_2()
            .border_color(color)
            .when(is_chosen, |ring| ring.child(div().size(px(10.0)).rounded_full().bg(theme.text)));
        let detail = reason.detail.clone();
        focusable(("reason", index), theme)
            .role(Role::RadioButton)
            .when_some(self.options.get(index), |option, focus| option.track_focus(focus))
            .min_h(px(40.0))
            .p_2()
            .flex()
            .items_center()
            .gap_4()
            .rounded(px(8.0))
            .hover(move |style| style.bg(hover))
            .child(ring)
            .child(
                div().flex_1().min_w_0().child(reason.label.clone()).children(
                    detail.map(|text| div().text_size(px(12.0)).text_color(theme.text_secondary).child(text)),
                ),
            )
            .when(!reason.narrower.is_empty(), |option| option.child(Icon::Forward.view(20.0, theme.text_secondary)))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.chosen = Some(index);
                cx.notify();
            }))
    }

    fn render_body(&self, theme: &Theme, cx: &Context<Self>) -> AnyElement {
        let text = |text: SharedString| div().pt_3().text_color(theme.text_secondary).child(text);
        match &self.step {
            Step::Loading => div().py_8().flex().justify_center().child(spinner(theme)).into_any_element(),
            Step::Failed => text("The reasons didn't load. Check your internet connection.".into()).into_any_element(),
            Step::Done(said) => text(said.clone()).into_any_element(),
            Step::Checking { reason, .. } => {
                text("Is this what's wrong with it?".into())
                    .child(
                        div()
                            .mt_3()
                            .p_3()
                            .rounded(px(8.0))
                            .bg(theme.chip)
                            .text_color(theme.text)
                            .child(reason.label.clone())
                            .children(reason.detail.clone().map(|detail| {
                                div().text_size(px(12.0)).text_color(theme.text_secondary).child(detail)
                            })),
                    )
                    .children(self.problem.clone().map(|problem| div().pt_3().text_color(theme.text).child(problem)))
                    .into_any_element()
            }
            Step::Choosing { .. } => {
                let options = self.reasons().iter().enumerate();
                let options = options.map(|(index, reason)| self.render_option(index, reason, theme, cx));
                div().pt_3().flex().flex_col().children(options).into_any_element()
            }
        }
    }
}

impl Render for ReportDialog {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(look) = self.presence.look(cx) else { return Empty.into_any_element() };
        if self.wants_focus {
            self.wants_focus = false;
            if self.back.is_none() {
                self.back = window.focused(cx);
            }
            cx.defer_in(window, |this, window, cx| this.focus_first(window, cx));
        }
        let theme = cx.global::<Theme>();
        let title: SharedString = match &self.step {
            Step::Choosing { form, narrowed } => match narrowed.and_then(|index| form.reasons.get(index)) {
                Some(reason) => reason.label.clone().into(),
                None => form.title.clone().into(),
            },
            Step::Checking { form, .. } => form.title.clone().into(),
            Step::Done(_) => "Report sent".into(),
            Step::Loading | Step::Failed => word(Word::Report, cx),
        };
        let is_later = matches!(&self.step, Step::Checking { .. } | Step::Choosing { narrowed: Some(_), .. });
        let cancel = match &self.step {
            Step::Choosing { form, narrowed: None } => theirs(form.cancel.as_deref(), word(Word::Cancel, cx)),
            _ if is_later => "Back".into(),
            _ => word(Word::Cancel, cx),
        };
        let go_on = match &self.step {
            Step::Loading | Step::Choosing { .. } => "Next".into(),
            Step::Failed => "Try again".into(),
            Step::Done(_) => word(Word::Close, cx),
            Step::Checking { form, .. } => theirs(form.send.as_deref(), word(Word::Report, cx)),
        };
        let can_go_on = self.can_go_on();
        let mut buttons = Vec::with_capacity(2);
        if !matches!(self.step, Step::Done(_)) {
            buttons.push(
                dialog_button("cancel-report", cancel, theme)
                    .track_focus(&self.cancel)
                    .on_click(cx.listener(|this, _, window, cx| this.step_back(window, cx))),
            );
        }
        buttons.push(
            dialog_button("go-on", go_on, theme)
                .track_focus(&self.go_on)
                .map(
                    |button| {
                        if can_go_on { button.text_color(theme.link) } else { button.opacity(0.5).cursor_default() }
                    },
                )
                .on_click(cx.listener(|this, _, window, cx| this.go_on(window, cx))),
        );
        let dialog = Dialog { look, width: WIDTH, title, body: self.render_body(theme, cx), buttons };
        let this = cx.weak_entity();
        let dialog = dialog.view_scrolled(Some(&self.scroll), theme, window, move |window, cx| {
            let _ = this.update(cx, |this, cx| this.close(window, cx));
        });
        div().on_key_down(cx.listener(Self::on_key)).child(dialog).into_any_element()
    }
}

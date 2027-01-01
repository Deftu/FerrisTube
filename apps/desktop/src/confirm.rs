use std::rc::Rc;

use ferristube_backend::{Word, word};
use ferristube_innertube::Question;
use gpui::prelude::*;
use gpui::{App, Context, Empty, FocusHandle, KeyDownEvent, SharedString, Window, div};

use crate::dialog::{Dialog, FrameKey, dialog_button, frame_key};
use crate::motion::Presence;
use crate::theme::Theme;

const WIDTH: f32 = 440.0;

type Answer = Rc<dyn Fn(&mut Window, &mut App)>;

// Asks before something that can't be undone.
pub struct Confirm {
    presence: Presence,
    title: SharedString,
    lines: Vec<SharedString>,
    answer: SharedString,
    act: Option<Answer>,
    cancel: FocusHandle,
    confirm: FocusHandle,
    // What had the focus before.
    back: Option<FocusHandle>,
}

impl Confirm {
    pub fn new(cx: &mut Context<Self>) -> Self {
        Self {
            presence: Presence::hidden(),
            title: SharedString::default(),
            lines: Vec::new(),
            answer: SharedString::default(),
            act: None,
            cancel: cx.focus_handle(),
            confirm: cx.focus_handle(),
            back: None,
        }
    }

    pub fn ask(
        &mut self,
        question: Question,
        act: impl Fn(&mut Window, &mut App) + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.title = question.title.into();
        self.lines = question.lines.into_iter().map(Into::into).collect();
        self.answer = question.answer.into();
        self.act = Some(Rc::new(act));
        self.back = window.focused(cx);
        self.presence.set(true);
        window.focus(&self.cancel, cx);
        cx.notify();
    }

    pub fn is_open(&self) -> bool {
        self.act.is_some()
    }

    // For when what it asks about is gone.
    pub fn drop_question(&mut self, cx: &mut Context<Self>) {
        self.act = None;
        self.presence.set(false);
        cx.notify();
    }

    fn close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.drop_question(cx);
        if let Some(back) = self.back.take() {
            window.focus(&back, cx);
        }
    }

    fn confirm(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let act = self.act.take();
        self.close(window, cx);
        if let Some(act) = act {
            // It may change this very question.
            window.defer(cx, move |window, cx| act(window, cx));
        }
    }

    fn on_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        match frame_key(event, &[&self.cancel, &self.confirm], window, cx) {
            Some(FrameKey::Close) => self.close(window, cx),
            Some(FrameKey::Moved) => {}
            None => return,
        }
        cx.stop_propagation();
    }
}

impl Render for Confirm {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(look) = self.presence.look(cx) else { return Empty.into_any_element() };
        let theme = cx.global::<Theme>();
        let cancel = dialog_button("cancel", word(Word::Cancel, cx), theme)
            .track_focus(&self.cancel)
            .on_click(cx.listener(|this, _, window, cx| this.close(window, cx)));
        let confirm = dialog_button("confirm", self.answer.clone(), theme)
            .track_focus(&self.confirm)
            .text_color(theme.link)
            .on_click(cx.listener(|this, _, window, cx| this.confirm(window, cx)));
        let dialog = Dialog {
            look,
            width: WIDTH,
            title: self.title.clone(),
            body: lines(&self.lines, theme).into_any_element(),
            buttons: vec![cancel, confirm],
        };
        let this = cx.weak_entity();
        let dialog = dialog.view(theme, window, move |window, cx| {
            let _ = this.update(cx, |this, cx| this.close(window, cx));
        });
        div().on_key_down(cx.listener(Self::on_key)).child(dialog).into_any_element()
    }
}

pub fn lines(lines: &[SharedString], theme: &Theme) -> impl IntoElement + use<> {
    div()
        .flex()
        .flex_col()
        .gap_2()
        .pt_2()
        .text_color(theme.text_secondary)
        .children(lines.iter().cloned().map(|line| div().child(line)))
}

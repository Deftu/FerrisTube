use ferristube_innertube::{EditFailure, ReportForm, ReportReason};
use ferristube_ui::icons::Icon;
use gpui::{Context, SharedString};

use super::{LiveChat, LiveChatEvent};
use crate::sheet::{Entry, Menu};

// YouTube has the reasons. Nothing goes out before the person has chosen one and said so once more.
impl LiveChat {
    pub(super) fn ask_for_reasons(&mut self, form: ReportForm, cx: &mut Context<Self>) {
        let youtube = self.backend.youtube.clone();
        let Some(who) = youtube.account().identity() else { return };
        let reasons = self.backend.run(async move { youtube.report_reasons(&who, &form).await });
        self.menu_load = Some(cx.spawn(async move |this, cx| {
            let reasons = reasons.await;
            let _ = this.update(cx, |this, cx| match reasons {
                Ok(form) if this.is_seen => {
                    let send = form.send.unwrap_or_else(|| "Report".to_owned());
                    Self::offer_reasons(form.title.into(), form.reasons, &send.into(), cx);
                }
                Ok(_) => {}
                Err(error) => {
                    log::warn!("{error:#}");
                    Self::say("Couldn't load. Try again.", cx);
                }
            });
        }));
    }

    fn offer_reasons(title: SharedString, reasons: Vec<ReportReason>, send: &SharedString, cx: &mut Context<Self>) {
        let entries = reasons.into_iter().map(|reason| {
            let (label, send) = (SharedString::from(reason.label.clone()), send.clone());
            let choose = Self::act(cx, move |_, cx| Self::choose_reason(&reason, &send, cx));
            Entry::choice(label, false, choose)
        });
        let entries = entries.collect();
        cx.emit(LiveChatEvent::Menu(Menu { title: Some(title), entries, ..Menu::default() }));
    }

    fn choose_reason(reason: &ReportReason, send: &SharedString, cx: &mut Context<Self>) {
        let title = SharedString::from(reason.label.clone());
        if !reason.narrower.is_empty() {
            return Self::offer_reasons(title, reason.narrower.clone(), send, cx);
        }
        let Some(action) = reason.action.clone() else { return };
        let report = Self::act(cx, move |this, cx| this.report(action.clone(), cx));
        cx.emit(LiveChatEvent::Menu(Menu {
            title: Some(title),
            note: reason.detail.clone().map(Into::into),
            entries: vec![Entry::new(Icon::ReportHistory, send.clone(), report)],
            ..Menu::default()
        }));
    }

    fn report(&self, action: String, cx: &Context<Self>) {
        let youtube = self.backend.youtube.clone();
        let Some(who) = youtube.account().identity() else { return };
        let sent = self.backend.run(async move { Ok(youtube.send_report(&who, &action).await) });
        cx.spawn(async move |this, cx| {
            let answer = sent.await.unwrap_or_else(|error| Err(EditFailure::Unclear(error)));
            let _ = this.update(cx, |_, cx| match answer {
                Ok(said) => Self::say(said.unwrap_or_else(|| "Thanks for reporting".to_owned()), cx),
                Err(failure) => Self::say_failure(&failure, cx),
            });
        })
        .detach();
    }
}

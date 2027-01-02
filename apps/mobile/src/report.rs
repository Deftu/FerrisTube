use std::cell::Cell;
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};

use ferristube_account::Identity;
use ferristube_backend::{Backend, Word, theirs, unless_offline, word};
use ferristube_innertube::{EditFailure, ReportForm, ReportReason};
use ferristube_text as text;
use ferristube_ui::icons::Icon;
use gpui::{App, SharedString, Window};
use log::Level;

use crate::notice::Notice;
use crate::sheet::{Entry, Menu, Sheet};

// Tells its sheets apart from others that wait for something.
static SHEETS: AtomicU64 = AtomicU64::new(1 << 33);

// Who reports, and what YouTube calls the last button.
#[derive(Clone)]
struct Reporter {
    who: Identity,
    send: SharedString,
}

// Asks what is wrong with something. YouTube has the reasons, and nothing goes out before one of them was chosen and
// the last button pressed.
pub fn report(form: ReportForm, cx: &mut App) {
    let backend = cx.global::<Backend>().clone();
    let Some(who) = backend.youtube.account().identity() else {
        return Notice::tell(text::account::SIGN_IN_REPORT.get(), cx);
    };
    let id = Some(SHEETS.fetch_add(1, Ordering::Relaxed));
    let menu = Menu { id, title: Some(word(Word::Report, cx)), ..Menu::default() };
    Sheet::ask(Menu { is_waiting: true, ..menu.clone() }, cx);
    let (youtube, asker, asked) = (backend.youtube.clone(), who.clone(), form.clone());
    let reasons = backend.run(async move { youtube.report_reasons(&asker, &asked).await });
    cx.spawn(async move |cx| {
        let reasons = reasons.await;
        cx.update(|cx| {
            let menu = match reasons {
                Ok(found) => {
                    let send = theirs(found.send.as_deref(), word(Word::Report, cx));
                    let entries = entries(found.reasons, &Reporter { who, send });
                    Menu { title: Some(found.title.into()), entries, ..menu }
                }
                Err(error) => {
                    log::log!(unless_offline(&error, Level::Warn), "the reasons for a report didn't load: {error:#}");
                    let again = move |_: &mut Window, cx: &mut App| report(form.clone(), cx);
                    let entries = vec![Entry::new(Icon::Replay, text::common::TRY_AGAIN.get(), Rc::new(again))];
                    Menu { note: Some(text::reports::REASONS_NOT_LOADED.get().into()), entries, ..menu }
                }
            };
            Sheet::renew_open(menu, cx);
        });
    })
    .detach();
}

fn entries(reasons: Vec<ReportReason>, reporter: &Reporter) -> Vec<Entry> {
    let entry = |reason: ReportReason| {
        let (label, reporter) = (reason.label.clone(), reporter.clone());
        Entry::choice(label, false, Rc::new(move |_, cx| choose(&reason, &reporter, cx)))
    };
    reasons.into_iter().map(entry).collect()
}

fn choose(reason: &ReportReason, reporter: &Reporter, cx: &mut App) {
    let title = Some(reason.label.clone().into());
    if !reason.narrower.is_empty() {
        let entries = entries(reason.narrower.clone(), reporter);
        return Sheet::ask(Menu { title, entries, ..Menu::default() }, cx);
    }
    let Some(action) = reason.action.clone() else { return };
    let (who, is_sent) = (reporter.who.clone(), Cell::new(false));
    let send = move |_: &mut Window, cx: &mut App| {
        // The sheet still takes fingers while it goes.
        if !is_sent.replace(true) {
            send(who.clone(), action.clone(), cx);
        }
    };
    let entries = vec![Entry::new(Icon::ReportHistory, reporter.send.clone(), Rc::new(send))];
    let note = reason.detail.clone().map(Into::into);
    Sheet::ask(Menu { title, note, entries, ..Menu::default() }, cx);
}

fn send(who: Identity, action: String, cx: &App) {
    let backend = cx.global::<Backend>().clone();
    cx.spawn(async move |cx| {
        let youtube = backend.youtube.clone();
        let sent = backend.run(async move { Ok(youtube.send_report(&who, &action).await) }).await;
        let text = match sent.unwrap_or_else(|error| Err(EditFailure::Unclear(error))) {
            Ok(said) => said.unwrap_or_else(|| text::reports::SENT.get().into()).into(),
            Err(failure) => {
                log::warn!("a report wasn't sent: {failure}");
                SharedString::from(match failure {
                    EditFailure::Refused(_) => text::reports::NOT_SENT.get(),
                    EditFailure::Unclear(_) => text::reports::UNCLEAR.get(),
                })
            }
        };
        cx.update(|cx| Notice::tell(text, cx));
    })
    .detach();
}

use ferristube_backend::{Word, word};
use gpui::prelude::*;
use gpui::{AnyElement, App, Context, FocusHandle, SharedString, Window};

use super::cleaner::Cleaner;
use super::kind::Kind;
use super::list_name::{ListName, grouped};
use super::work::estimate;
use crate::confirm::lines;
use crate::dialog::{Dialog, cycle_focus, dialog_button};
use crate::motion::Presence;
use crate::theme::Theme;

const NAMED: usize = 3;
const WIDTH: f32 = 440.0;

#[derive(Clone, Copy, PartialEq, Eq)]
enum About {
    Remove,
    Undo,
}

pub struct Question {
    about: About,
    title: SharedString,
    lines: Vec<SharedString>,
    answer: &'static str,
    presence: Presence,
    cancel: FocusHandle,
    confirm: FocusHandle,
}

impl Question {
    pub fn is_open(&self) -> bool {
        self.presence.is_shown()
    }

    // There is nowhere else to go with Tab.
    pub fn next_control(&self, window: &mut Window, cx: &mut App) {
        cycle_focus(&[&self.cancel, &self.confirm], false, window, cx);
    }
}

impl<K: Kind> Cleaner<K> {
    pub(super) fn ask_to_remove(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let count = self.table.selected_count();
        if count == 0 || !self.can_change() {
            return;
        }
        let title = match K::LIST {
            ListName::WatchLater => format!("Remove {} from Watch later?", K::LIST.count(count)),
            ListName::Subscriptions => format!("Unsubscribe from {}?", K::LIST.count(count)),
        };
        let mut lines = vec![names(self.table.selected_as_shown().map(|row| K::name(row).as_ref()), count)];
        lines.push(match K::LIST {
            ListName::WatchLater => "You can undo this later. Undo puts videos at the end of the list.".into(),
            ListName::Subscriptions => {
                "You can undo this later, but not your bell settings. You'd have to set those again.".into()
            }
        });
        let lost = self.table.selected().filter(|row| !K::can_return(row)).count();
        if lost > 0 {
            let who = if lost == 1 { "1 of them isn't".into() } else { format!("{} of them aren't", grouped(lost)) };
            lines.push(format!("{who} available anymore and can't be put back."));
        }
        if let Some(time) = estimate::<K>(count) {
            lines.push(format!("This takes {time}. You can stop it at any time."));
        }
        self.ask(About::Remove, title, lines, K::LIST.remove(), window, cx);
    }

    pub(super) fn ask_to_undo(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(receipt) = self.undoable().map(|at| &self.receipts[at]).filter(|_| self.can_change()) else { return };
        let count = receipt.returnable().count();
        let (title, note) = match K::LIST {
            ListName::WatchLater => (
                format!("Put {} back in Watch later?", K::LIST.count(count)),
                if count == 1 { "It goes to the end of the list." } else { "They go to the end of the list." },
            ),
            ListName::Subscriptions => (
                format!("Subscribe to {} again?", K::LIST.count(count)),
                "Your bell settings don't come back. You have to set those again.",
            ),
        };
        let mut lines = vec![names(receipt.returnable().map(|(_, item)| item.name.as_str()), count), note.to_owned()];
        if let Some(time) = estimate::<K>(count) {
            lines.push(format!("This takes {time}. You can stop it at any time."));
        }
        let answer = if K::LIST == ListName::WatchLater { "Put back" } else { "Subscribe" };
        self.ask(About::Undo, title, lines, answer, window, cx);
    }

    fn ask(
        &mut self,
        about: About,
        title: String,
        lines: Vec<String>,
        answer: &'static str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (cancel, confirm) = (cx.focus_handle(), cx.focus_handle());
        window.focus(&cancel, cx);
        let lines = lines.into_iter().map(Into::into).collect();
        let presence = Presence::opening();
        self.question = Some(Question { about, title: title.into(), lines, answer, presence, cancel, confirm });
        cx.notify();
    }

    pub(super) fn close_question(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(question) = self.question.as_mut().filter(|question| question.is_open()) {
            question.presence.set(false);
            window.focus(&self.list_focus, cx);
            self.arrange(cx);
        }
    }

    fn confirm(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(about) = self.question.as_ref().filter(|question| question.is_open()).map(|question| question.about)
        else {
            return;
        };
        match about {
            About::Remove => self.remove_selected(cx),
            About::Undo => self.undo(cx),
        }
        self.close_question(window, cx);
    }

    pub(super) fn render_question(&self, theme: &Theme, window: &Window, cx: &Context<Self>) -> Option<AnyElement> {
        let question = self.question.as_ref()?;
        let look = question.presence.look(cx)?;
        let cancel = dialog_button("cancel", word(Word::Cancel, cx), theme)
            .track_focus(&question.cancel)
            .on_click(cx.listener(|this, _, window, cx| this.close_question(window, cx)));
        let confirm = dialog_button("confirm", question.answer, theme)
            .track_focus(&question.confirm)
            .text_color(theme.link)
            .on_click(cx.listener(|this, _, window, cx| this.confirm(window, cx)));
        let dialog = Dialog {
            look,
            width: WIDTH,
            title: question.title.clone(),
            body: lines(&question.lines, theme).into_any_element(),
            buttons: vec![cancel, confirm],
        };
        let this = cx.weak_entity();
        Some(dialog.view(theme, window, move |window, cx| {
            let _ = this.update(cx, |this, cx| this.close_question(window, cx));
        }))
    }
}

// "“One”, “Two”, “Three” and 9 more"
fn names<'a>(names: impl Iterator<Item = &'a str>, count: usize) -> String {
    let named: Vec<_> = names.take(NAMED).map(|name| format!("“{}”", shortened(name))).collect();
    match count.saturating_sub(named.len()) {
        0 => named.join(", "),
        more => format!("{} and {} more", named.join(", "), grouped(more)),
    }
}

fn shortened(name: &str) -> String {
    const MAX: usize = 60;
    match name.char_indices().nth(MAX) {
        Some((end, _)) => format!("{}…", name[..end].trim_end()),
        None => name.to_owned(),
    }
}

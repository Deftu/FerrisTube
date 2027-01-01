use ferristube_log::{is_detailed, set_detailed};
use gpui::prelude::*;
use gpui::{Context, Div, Role, div};

use super::SettingsPage;
use super::buttons::button;
use super::rows::{card, heading, row};
use crate::fault_report::{ISSUES, Saved, save_report};
use crate::form::link;
use crate::navigation::PageEvent;
use crate::settings::{Folders, Settings};
use crate::theme::Theme;

// The id, the name, and what it does.
pub const REPORT: (&str, &str, &str) = (
    "save-report",
    "Save a report",
    "One text file with what FerrisTube did the last times, and facts about your computer. It leaves out your account, \
     passwords, searches and titles. Read it, then decide who gets it. FerrisTube never sends it.",
);
pub const LOGS: (&str, &str, &str) =
    ("open-logs", "Log folder", "FerrisTube keeps the logs of the last five times it was open, 10 MB at most.");
pub const DETAILED: (&str, &str, &str) = (
    "detailed-log",
    "Detailed logging",
    "Also writes down which videos and channels you open, for when we ask you to. Turns itself off after a day.",
);
pub const ISSUE: &str = "report-bug";

impl SettingsPage {
    pub(super) fn render_faults(&self, theme: &Theme, cx: &Context<Self>) -> Div {
        let (id, name, note) = REPORT;
        let save = self
            .reachable(button(id, "Save", theme), id, true)
            .role(Role::Button)
            .aria_label(name)
            .on_click(cx.listener(|_, _, _, cx| Self::save_report(cx)));
        let report = self.marked(row("save-report-row", name, Some(note), theme).child(save), id, theme, cx);
        let (id, name, note) = LOGS;
        let open = self
            .reachable(button(id, "Open", theme), id, true)
            .role(Role::Button)
            .aria_label("Open the log folder")
            .on_click(|_, _, cx| cx.open_with_system(&cx.global::<Folders>().logs));
        let logs = self.marked(row("open-logs-row", name, Some(note), theme).child(open), id, theme, cx);
        let (id, name, note) = DETAILED;
        let is_on = is_detailed();
        let detailed =
            self.switch_row(id, name, Some(note), is_on, true, theme, cx).on_click(cx.listener(move |_, _, _, cx| {
                cx.global_mut::<Settings>().detailed_log_until = set_detailed(!is_on);
                cx.global::<Settings>().save(cx);
                cx.notify();
            }));
        let issue = self.reachable(link((ISSUE, 1_usize), "GitHub", ISSUES, theme), ISSUE, true);
        let issue = self.marked(row(ISSUE, "Report a bug", None, theme).child(issue), ISSUE, theme, cx);
        div()
            .child(heading("If something goes wrong", None, theme))
            .child(card(theme).child(report).child(issue).child(logs).child(detailed))
    }

    fn save_report(cx: &mut Context<Self>) {
        let saved = save_report(cx);
        cx.spawn(async move |this, cx| {
            let notice = match saved.await {
                Saved::Yes => "Report saved. Read it before you share it.",
                Saved::No => return,
                Saved::Failed => "The report wasn't saved. Try another folder.",
            };
            let _ = this.update(cx, |_, cx| cx.emit(PageEvent::Notice(notice.into())));
        })
        .detach();
    }
}

use ferristube_log::{has_details, is_detailed, set_detailed};
use ferristube_ui::theme::Theme;
use gpui::prelude::*;
use gpui::{Context, Div, Stateful};

use super::SettingsPage;
use super::rows::{leads, row, switch_row};
use crate::destination::{Destination, PageEvent};
use crate::fault_report::{ISSUES, Saved, save_report};
use crate::settings::Settings;

const REPORT: &str = "One text file with what FerrisTube did the last times, and facts about your phone. It leaves out \
                      your account, passwords, searches and titles. Read it, then decide who gets it. FerrisTube never \
                      sends it.";
// As long as there is something to leave out.
const WITH_IDS: &str = "One text file with what FerrisTube did the last times, and facts about your phone. \"Detailed \
                        logging\" was on, so it also has the IDs of videos and channels you opened. It leaves out your \
                        account, passwords, searches and titles. Read it, then decide who gets it. FerrisTube never \
                        sends it.";
const WITHOUT_IDS: &str = "The same report, but nobody can look up which videos and channels you opened.";
const DETAILED: &str =
    "Also writes down which videos and channels you open, for when we ask you to. Turns itself off after a day.";

impl SettingsPage {
    pub(super) fn render_faults(theme: &Theme, cx: &Context<Self>) -> Vec<Stateful<Div>> {
        let has_details = has_details();
        let note = if has_details { WITH_IDS } else { REPORT };
        let report = row("save-report", "Save a report".into(), Some(note), theme)
            .on_click(cx.listener(|_, _, _, cx| Self::save_report(true, cx)));
        let without_ids = has_details.then(|| {
            row("save-report-without-ids", "Save a report without IDs".into(), Some(WITHOUT_IDS), theme)
                .on_click(cx.listener(|_, _, _, cx| Self::save_report(false, cx)))
        });
        let issue = leads(row("report-bug", "Report a bug".into(), None, theme), theme)
            .on_click(cx.listener(|_, _, _, cx| cx.emit(PageEvent::Go(Destination::Outside(ISSUES.into())))));
        let is_on = is_detailed();
        let detailed = switch_row("detailed-log", "Detailed logging".into(), Some(DETAILED), is_on, theme).on_click(
            move |_, _, cx| {
                Settings::change(|settings| settings.detailed_log_until = set_detailed(!is_on), cx);
                cx.refresh_windows();
            },
        );
        [Some(report), without_ids, Some(issue), Some(detailed)].into_iter().flatten().collect()
    }

    fn save_report(keeps_ids: bool, cx: &mut Context<Self>) {
        let saved = save_report(keeps_ids, cx);
        cx.spawn(async move |this, cx| {
            let notice = match saved.await {
                Saved::Yes => "Report saved. Read it before you share it.",
                Saved::No => return,
                Saved::Failed => "The report wasn't saved. Try another folder.",
            };
            let _ = this.update(cx, |_, cx| cx.emit(PageEvent::Say(notice.into())));
        })
        .detach();
    }
}

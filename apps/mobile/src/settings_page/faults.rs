use ferristube_log::{is_detailed, set_detailed};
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
const DETAILED: &str =
    "Also writes down which videos and channels you open, for when we ask you to. Turns itself off after a day.";

impl SettingsPage {
    pub(super) fn render_faults(theme: &Theme, cx: &Context<Self>) -> Vec<Stateful<Div>> {
        let report = row("save-report", "Save a report".into(), Some(REPORT), theme)
            .on_click(cx.listener(|_, _, _, cx| Self::save_report(cx)));
        let issue = leads(row("report-bug", "Report a bug".into(), None, theme), theme)
            .on_click(cx.listener(|_, _, _, cx| cx.emit(PageEvent::Go(Destination::Outside(ISSUES.into())))));
        let is_on = is_detailed();
        let detailed = switch_row("detailed-log", "Detailed logging".into(), Some(DETAILED), is_on, theme).on_click(
            move |_, _, cx| {
                Settings::change(|settings| settings.detailed_log_until = set_detailed(!is_on), cx);
                cx.refresh_windows();
            },
        );
        vec![report, issue, detailed]
    }

    fn save_report(cx: &mut Context<Self>) {
        let saved = save_report(cx);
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

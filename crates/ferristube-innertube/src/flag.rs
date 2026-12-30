use anyhow::{Context, Result, anyhow};
use ferristube_account::Identity;
use serde_json::{Value, json};

use crate::api::YouTube;
use crate::edit::EditFailure;
use crate::json::{array, find, find_all, text};
use crate::menu::menu_items;

// Leads to the reasons for reporting something. Only there where YouTube offers it to this person.
#[derive(Clone, Debug, PartialEq)]
pub struct ReportForm {
    params: String,
}

// An entry of a menu for reporting something, in YouTube's words.
#[derive(Clone, Debug)]
pub struct ReportOffer {
    pub label: String,
    // Missing while signed out.
    pub form: Option<ReportForm>,
}

#[derive(Clone, Debug)]
pub struct ReportReasons {
    pub title: String,
    pub reasons: Vec<ReportReason>,
    pub send: Option<String>,
    pub cancel: Option<String>,
}

#[derive(Clone, Debug)]
pub struct ReportReason {
    pub label: String,
    pub detail: Option<String>,
    // To choose from once this one is chosen.
    pub narrower: Vec<ReportReason>,
    // For `YouTube::send_report`.
    pub action: Option<String>,
}

impl ReportForm {
    // `menu` is a ⋮ button, with its menu inside.
    pub(crate) fn read(menu: &Value) -> Option<Self> {
        menu_items(menu).into_iter().find_map(|item| Self::of_command(item.command))
    }

    // Asks to sign in first where nobody is.
    pub(crate) fn of_command(command: &Value) -> Option<Self> {
        let params = find(command, "getReportFormEndpoint")?["params"].as_str()?;
        Some(Self { params: params.to_owned() })
    }
}

impl ReportOffer {
    pub(crate) fn read(menu: &Value) -> Option<Self> {
        let item = menu_items(menu).into_iter().find(|item| item.icon == "FLAG")?;
        Some(Self { form: ReportForm::of_command(item.command), label: item.label })
    }
}

impl YouTube {
    pub async fn report_reasons(&self, who: &Identity, form: &ReportForm) -> Result<ReportReasons> {
        let answer = self.edit(who, "flag/get_form", json!({"params": form.params})).await;
        let answer = answer.map_err(|failure| anyhow!("loading the reasons for a report: {failure}"))?;
        ReportReasons::read(&answer).context("YouTube sent no reasons for a report")
    }

    // Returns what YouTube says to it.
    pub async fn send_report(&self, who: &Identity, action: &str) -> Result<Option<String>, EditFailure> {
        let answer = self.edit(who, "flag/flag", json!({"action": action})).await?;
        let result = find(&answer, "actionResult").unwrap_or(&Value::Null);
        if result["status"].as_str().is_some_and(|status| status != "STATUS_SUCCEEDED") {
            return Err(EditFailure::Refused(anyhow!("YouTube didn't take the report")));
        }
        let said = ["responseText", "dialogMessages"].into_iter().find_map(|name| {
            let said = find(&answer, name)?;
            text(said).or_else(|| array(said).iter().find_map(text))
        });
        Ok(said.filter(|said| !said.trim().is_empty()))
    }
}

impl ReportReasons {
    fn read(answer: &Value) -> Option<Self> {
        let form = find(answer, "reportFormModalRenderer")?;
        let reasons = ReportReason::read_all(&form["optionsSupportedRenderers"]);
        let button = |name: &str| text(&find(&form[name], "buttonRenderer")?["text"]);
        (!reasons.is_empty()).then(|| Self {
            title: text(&form["title"]).unwrap_or_else(|| "Report".to_owned()),
            reasons,
            send: button("submitButton"),
            cancel: button("cancelButton"),
        })
    }
}

impl ReportReason {
    fn read_all(options: &Value) -> Vec<Self> {
        let mut found = Vec::new();
        find_all(options, "optionSelectableItemRenderer", &mut found);
        found.into_iter().filter_map(Self::read).collect()
    }

    // Leaves out what leads nowhere, such as a form on another website.
    fn read(option: &Value) -> Option<Self> {
        let narrower = Self::read_all(&option["subOptions"]);
        let action = find(&option["submitEndpoint"], "flagAction").and_then(Value::as_str).map(str::to_owned);
        if narrower.is_empty() && action.is_none() {
            return None;
        }
        Some(Self { label: text(&option["text"])?, detail: text(&option["subtext"]), narrower, action })
    }
}

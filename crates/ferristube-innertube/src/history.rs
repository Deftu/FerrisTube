use anyhow::{Context, Result, anyhow};
use ferristube_account::Identity;
use serde_json::{Value, json};

use crate::api::YouTube;
use crate::cards::Card;
use crate::config::Config;
use crate::edit::EditFailure;
use crate::feed::Feed;
use crate::json::{array, find, text};
use crate::menu::{Question, menu_items};

const HISTORY: &str = "FEhistory";

#[derive(Clone, Debug, Default)]
pub struct History {
    pub feed: Feed,
    pub tools: HistoryTools,
}

// The column beside the list.
#[derive(Clone, Debug, Default)]
pub struct HistoryTools {
    pub search: Option<HistorySearch>,
    pub switches: Vec<HistorySwitch>,
    pub links: Vec<HistoryLink>,
}

#[derive(Clone, Debug)]
pub struct HistorySearch {
    pub hint: String,
    params: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HistoryAction {
    Clear,
    Pause,
    Resume,
}

#[derive(Clone, Debug)]
pub struct HistorySwitch {
    pub action: HistoryAction,
    // YouTube also has these for what was searched for.
    pub is_about_searches: bool,
    pub label: String,
    pub question: Question,
    // What to say once it's done.
    pub done: Option<String>,
    pub token: FeedbackToken,
}

#[derive(Clone, Debug)]
pub struct HistoryLink {
    pub label: String,
    pub url: String,
}

// Stands for one change that YouTube offers. Only works for the account that got it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FeedbackToken(String);

impl YouTube {
    pub async fn history(&self, who: &Identity) -> Result<History> {
        self.read_history(who, json!({"browseId": HISTORY})).await.context("loading your history")
    }

    pub async fn search_history(&self, who: &Identity, search: &HistorySearch, query: &str) -> Result<History> {
        let mut body = json!({"browseId": HISTORY, "query": query});
        if let Some(params) = &search.params {
            body["params"] = json!(params);
        }
        self.read_history(who, body).await.context("searching your history")
    }

    async fn read_history(&self, who: &Identity, body: Value) -> Result<History> {
        // The page is for reading, so it's in the person's own language.
        let language = self.config().await?.language.clone();
        let config = Config { language, ..self.config_of(who).await? };
        let response = self.web_as(&config, "browse", body).await?;
        Ok(History { feed: Feed::read(&response["contents"]), tools: HistoryTools::read(&response["contents"]) })
    }

    pub async fn give_feedback(&self, who: &Identity, token: &FeedbackToken) -> Result<(), EditFailure> {
        let response = self.edit(who, "feedback", json!({"feedbackTokens": [token.0]})).await?;
        match response["feedbackResponses"][0]["isProcessed"].as_bool() {
            Some(true) => Ok(()),
            Some(false) => Err(EditFailure::Refused(anyhow!("YouTube didn't change the history"))),
            None => Err(EditFailure::Unclear(anyhow!("YouTube didn't say whether it changed the history"))),
        }
    }
}

impl FeedbackToken {
    // From a command, or the token itself.
    pub(crate) fn read(command: &Value) -> Option<Self> {
        find(command, "feedbackToken").and_then(text).or_else(|| Some(command.as_str()?.to_owned())).map(Self)
    }

    pub(crate) fn as_str(&self) -> &str {
        &self.0
    }

    // The one that takes a video out of the history. `card` is the whole renderer around it.
    pub(crate) fn of_removal(card: &Value) -> Option<Self> {
        let menu = &card["menu"];
        let is_removal = |button: &&Value| matches!(button["icon"]["iconType"].as_str(), Some("CLOSE" | "DELETE"));
        let buttons = array(&menu["menuRenderer"]["topLevelButtons"]).iter().map(|button| &button["buttonRenderer"]);
        if let Some(token) = buttons.into_iter().find(is_removal).and_then(Self::read) {
            return Some(token);
        }
        let sheet = &card["metadata"]["lockupMetadataViewModel"]["menuButton"];
        let items = [menu, sheet].into_iter().flat_map(menu_items);
        items.into_iter().find(|item| item.icon == "DELETE").and_then(|item| Self::read(item.command))
    }
}

impl HistoryTools {
    fn read(contents: &Value) -> Self {
        let mut tools = Self::default();
        for entry in find(contents, "browseFeedActionsRenderer").map_or(&[][..], |actions| array(&actions["contents"]))
        {
            if let Some(search) = entry.get("searchBoxRenderer") {
                tools.search = Some(HistorySearch {
                    hint: text(&search["placeholderText"]).unwrap_or_else(|| "Search watch history".into()),
                    params: find(&search["endpoint"], "params").and_then(text),
                });
            } else if let Some(button) = entry.get("buttonRenderer") {
                match HistorySwitch::read(button) {
                    Some(mut switch) => {
                        let is_clear = switch.action == HistoryAction::Clear;
                        // The ones for videos come first, and nothing else but their words tells them apart.
                        switch.is_about_searches =
                            tools.switches.iter().any(|other| (other.action == HistoryAction::Clear) == is_clear);
                        tools.switches.push(switch);
                    }
                    None => tools.links.extend(HistoryLink::read(&button["text"], &button["navigationEndpoint"])),
                }
            } else if let Some(link) = entry.get("compactLinkRenderer") {
                tools.links.extend(HistoryLink::read(&link["title"], &link["navigationEndpoint"]));
            }
        }
        tools
    }
}

impl HistorySwitch {
    fn read(button: &Value) -> Option<Self> {
        let action = match button["icon"]["iconType"].as_str()? {
            "DELETE" => HistoryAction::Clear,
            "PAUSE_OUTLINED" => HistoryAction::Pause,
            "PLAY_OUTLINED" => HistoryAction::Resume,
            _ => return None,
        };
        let command =
            [&button["navigationEndpoint"], &button["serviceEndpoint"]].into_iter().find(|it| it.is_object())?;
        let answer = &find(command, "confirmDialogRenderer")?["confirmEndpoint"];
        Some(Self {
            action,
            is_about_searches: false,
            label: text(&button["text"])?,
            question: Question::read(command)?,
            done: find(answer, "responseText").and_then(text),
            token: FeedbackToken::read(answer)?,
        })
    }
}

impl HistoryLink {
    fn read(label: &Value, command: &Value) -> Option<Self> {
        let url = command["urlEndpoint"]["url"].as_str()?;
        url.starts_with("https://").then_some(())?;
        Some(Self { label: text(label)?, url: url.to_owned() })
    }
}

// Under which name a video's removal is kept in `Section::removals`.
pub(crate) fn removal_of(card: &Card, renderer: &Value) -> Option<(String, FeedbackToken)> {
    let Card::Video(video) = card else { return None };
    Some((video.video_id.clone(), FeedbackToken::of_removal(renderer)?))
}

use ferristube_account::Identity;
use serde_json::{Value, json};

use crate::api::{SubscribeAction, YouTube};
use crate::edit::EditFailure;
use crate::json::{array, find, find_all, text};
use crate::menu::{Question, menu_items};

// What the button of a subscription offers.
#[derive(Clone, Debug, Default)]
pub struct ChannelBell {
    // Empty when YouTube didn't send any.
    pub choices: Vec<BellChoice>,
    pub unsubscribe: Option<Unsubscribe>,
}

#[derive(Clone, Debug)]
pub struct BellChoice {
    pub level: BellLevel,
    pub label: String,
    pub is_on: bool,
    params: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BellLevel {
    All,
    // Also what a new subscription starts with.
    Personalized,
    None,
}

#[derive(Clone, Debug)]
pub struct Unsubscribe {
    pub label: String,
    pub question: Option<Question>,
    params: Option<String>,
}

impl BellLevel {
    fn of_icon(icon: &str) -> Option<Self> {
        Some(match icon {
            "NOTIFICATIONS_ACTIVE" => Self::All,
            "NOTIFICATIONS_NONE" => Self::Personalized,
            "NOTIFICATIONS_OFF" => Self::None,
            _ => return None,
        })
    }

    // Such as "SUBSCRIPTION_NOTIFICATION_STATE_OCCASIONAL".
    fn of_state(state: &str) -> Option<Self> {
        Some(match state.rsplit('_').next()? {
            "ALL" => Self::All,
            "OCCASIONAL" | "PERSONALIZED" => Self::Personalized,
            "OFF" | "NONE" => Self::None,
            _ => return None,
        })
    }
}

impl ChannelBell {
    // `button` is a `subscribeButtonRenderer`.
    pub(crate) fn of_button(button: &Value) -> Self {
        let bell = &button["notificationPreferenceButton"]["subscriptionNotificationToggleButtonRenderer"];
        let mut bell_menu = Self::read(bell);
        let state = array(&bell["states"]).iter().find(|state| state["stateId"] == bell["currentStateId"]);
        let icon = state.and_then(|state| state["state"]["buttonRenderer"]["icon"]["iconType"].as_str());
        if !bell_menu.choices.iter().any(|choice| choice.is_on)
            && let Some(level) = icon.and_then(BellLevel::of_icon)
        {
            bell_menu.set(level);
        }
        bell_menu
    }

    // `button` is a `subscribeButtonViewModel`. What's on is in the updates that come with the page.
    pub(crate) fn of_view_model(button: &Value, response: &Value) -> Self {
        let mut bell = Self::read(&button["onShowSubscriptionOptions"]);
        let key = &button["notificationStateEntityStoreKeys"]["subsNotificationStateKey"];
        let updates = array(&response["frameworkUpdates"]["entityBatchUpdate"]["mutations"]);
        let entity = updates.iter().find(|update| key.is_string() && update["entityKey"] == *key);
        let level = entity.and_then(|update| {
            let fields = update["payload"].as_object()?.values().filter_map(Value::as_object).flatten();
            fields.filter(|(name, _)| *name != "key").find_map(|(_, value)| BellLevel::of_state(value.as_str()?))
        });
        if let Some(level) = level {
            bell.set(level);
        }
        bell
    }

    fn read(menu: &Value) -> Self {
        let mut bell = Self::default();
        let mut selected = Vec::new();
        find_all(menu, "menuServiceItemRenderer", &mut selected);
        let is_selected = |params: &str| {
            selected
                .iter()
                .any(|item| item["isSelected"] == true && find(item, "params").is_some_and(|it| it == params))
        };
        for item in menu_items(menu) {
            if let Some(endpoint) = find(item.command, "modifyChannelNotificationPreferenceEndpoint") {
                let Some((level, params)) = BellLevel::of_icon(item.icon).zip(text(&endpoint["params"])) else {
                    continue;
                };
                if bell.choices.iter().all(|choice| choice.level != level) {
                    bell.choices.push(BellChoice { level, label: item.label, is_on: is_selected(&params), params });
                }
            } else if let Some(endpoint) = find(item.command, "unsubscribeEndpoint") {
                bell.unsubscribe = Some(Unsubscribe {
                    label: item.label,
                    question: Question::read(item.command),
                    params: text(&endpoint["params"]),
                });
            }
        }
        bell
    }

    pub fn level(&self) -> Option<BellLevel> {
        self.choices.iter().find(|choice| choice.is_on).map(|choice| choice.level)
    }

    pub fn set(&mut self, level: BellLevel) {
        for choice in &mut self.choices {
            choice.is_on = choice.level == level;
        }
    }
}

impl YouTube {
    pub async fn set_bell(&self, who: &Identity, choice: &BellChoice) -> Result<(), EditFailure> {
        self.edit(who, "notification/modify_channel_preference", json!({"params": choice.params})).await?;
        Ok(())
    }

    // Without what YouTube sent for it, the channel is enough.
    pub async fn unsubscribe(
        &self,
        who: &Identity,
        channel_id: &str,
        sent: Option<&Unsubscribe>,
    ) -> Result<(), EditFailure> {
        let Some(params) = sent.and_then(|sent| sent.params.as_ref()) else {
            return self.change_subscription(who, channel_id, SubscribeAction::Unsubscribe).await;
        };
        let body = json!({"channelIds": [channel_id], "params": params});
        self.edit(who, "subscription/unsubscribe", body).await?;
        Ok(())
    }
}

use anyhow::{Context, Result};
use ferristube_account::Identity;
use serde_json::json;

use crate::api::{SubscribeAction, YouTube};
use crate::cards::{Card, FoundChannel};
use crate::edit::EditFailure;
use crate::feed::Feed;

#[derive(Clone, Debug, Default)]
pub struct Subscriptions {
    pub channels: Vec<FoundChannel>,
    pub next: Option<String>,
}

impl YouTube {
    // `token` comes from `Subscriptions::next`.
    pub async fn subscriptions(&self, who: &Identity, token: Option<&str>) -> Result<Subscriptions> {
        let config = self.config_of(who).await?;
        let body = match token {
            Some(token) => json!({"continuation": token}),
            None => json!({"browseId": "FEchannels"}),
        };
        let response = self.web_as(&config, "browse", body).await.context("loading your subscriptions")?;
        let feed = if token.is_some() { Feed::read_more(&response) } else { Feed::read(&response["contents"]) };
        let cards = feed.sections.into_iter().flat_map(|section| section.cards);
        let channels = cards.filter_map(|card| match card {
            Card::Channel(channel) => Some(channel),
            _ => None,
        });
        Ok(Subscriptions { channels: channels.collect(), next: feed.next })
    }

    pub async fn change_subscription(
        &self,
        who: &Identity,
        channel_id: &str,
        action: SubscribeAction,
    ) -> Result<(), EditFailure> {
        let endpoint = match action {
            SubscribeAction::Subscribe => "subscription/subscribe",
            SubscribeAction::Unsubscribe => "subscription/unsubscribe",
        };
        self.edit(who, endpoint, json!({"channelIds": [channel_id]})).await?;
        Ok(())
    }
}

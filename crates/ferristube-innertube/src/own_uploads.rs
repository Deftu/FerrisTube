use anyhow::{Context, Result};
use serde_json::{Value, json};

use crate::api::YouTube;
use crate::feed::{Feed, Message};
use crate::json::find_all;

const STUDIO: &str = "https://studio.youtube.com/channel/";

impl YouTube {
    // Every channel has a playlist of its uploads, whose ID only differs from its own in the second letter.
    pub(crate) async fn own_uploads(&self) -> Result<Feed> {
        let guide = self.web("guide", json!({})).await.context("looking for your channel")?;
        let Some(id) = own_channel(&guide) else {
            let message = Message { title: "You don't have a channel yet".into(), text: None };
            return Ok(Feed { message: Some(message), ..Feed::default() });
        };
        let body = json!({"browseId": format!("VLUU{id}")});
        let response = self.web("browse", body).await.context("loading your videos")?;
        Ok(Feed::read(&response["contents"]))
    }
}

// What follows the "UC" of the channel's ID. The guide's link to YouTube Studio has it.
fn own_channel(guide: &Value) -> Option<&str> {
    let mut urls = Vec::new();
    find_all(&guide["items"], "url", &mut urls);
    let id = urls.into_iter().filter_map(Value::as_str).find_map(|url| url.strip_prefix(STUDIO))?;
    let id = id.split(['/', '?']).next()?.strip_prefix("UC")?;
    (!id.is_empty() && id.bytes().all(|byte| byte.is_ascii_alphanumeric() || b"-_".contains(&byte))).then_some(id)
}

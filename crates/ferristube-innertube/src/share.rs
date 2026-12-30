use anyhow::{Context, Result};
use serde_json::{Value, json};

use crate::api::YouTube;
use crate::json::{find, text};

impl YouTube {
    // The link that the website's Share window shows. `code` comes from the video's page.
    pub async fn share_link(&self, code: &str) -> Result<String> {
        let body = json!({"serializedSharedEntity": code});
        let answer = self.web("share/get_share_panel", body).await.context("loading the link to share")?;
        let link = find(&answer, "copyLinkRenderer").and_then(|copy| text(&copy["shortUrl"]));
        link.filter(|link| link.starts_with("https://")).context("YouTube sent no link")
    }
}

pub(crate) fn share_code(response: &Value) -> Option<String> {
    let page = &response["contents"]["twoColumnWatchNextResults"]["results"];
    let endpoint = [page, &response["playerOverlays"]].into_iter().find_map(|part| {
        let endpoint = find(part, "shareEntityServiceEndpoint")?;
        text(&endpoint["serializedShareEntity"])
    });
    endpoint.filter(|code| !code.is_empty())
}

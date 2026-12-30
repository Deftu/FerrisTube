use std::time::Duration;

use anyhow::{Context, Result};
use reqwest::Error;
use reqwest::header::ACCEPT;
use serde_json::Value;

use crate::api::YouTube;
use crate::json::array;

const TIMEOUT: Duration = Duration::from_secs(10);
const ADDRESS: &str = "https://suggestqueries-clients6.youtube.com/complete/search";

impl YouTube {
    // What people search for that starts like `query`. Never signed in.
    pub async fn suggestions(&self, query: &str) -> Result<Vec<String>> {
        let locale = self.locale();
        let request = self
            .client()
            .get(ADDRESS)
            .query(&[("hl", &locale.language), ("gl", &locale.region)])
            .query(&[("client", "youtube"), ("ds", "yt"), ("xhr", "t"), ("oe", "utf-8"), ("q", query)])
            .header(ACCEPT, "application/json")
            .timeout(TIMEOUT);
        let response = async { request.send().await?.error_for_status()?.json::<Value>().await };
        // The address has the search in it, which shouldn't end up in a log.
        let response = response.await.map_err(Error::without_url).context("loading search suggestions")?;
        let suggestions = array(&response[1]).iter().filter_map(|suggestion| suggestion[0].as_str());
        Ok(suggestions.map(str::to_owned).collect())
    }
}

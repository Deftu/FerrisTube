use std::collections::HashMap;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, anyhow, bail, ensure};
use reqwest::header::{ACCEPT, RETRY_AFTER, USER_AGENT};
use reqwest::{Response, StatusCode, Url};
use serde::Deserialize;
use serde::de::DeserializeOwned;

use crate::{TIMEOUT, VideoContext, body, plain};

// Wikimedia limits clients that give no contact sooner.
const CLIENT_NAME: &str = concat!("FerrisTube/", env!("CARGO_PKG_VERSION"), " (", env!("CARGO_PKG_REPOSITORY"), ")");
const WIKIDATA: &str = "https://www.wikidata.org/w/api.php";
const WIKIPEDIA: &str = "https://en.wikipedia.org";
const WIKIPEDIA_ID: &str = "enwiki";
const SHORTEST_PAUSE: Duration = Duration::from_secs(60);
const LONGEST_PAUSE: Duration = Duration::from_secs(60 * 60);
const LONGEST_TITLE: usize = 200;
const LONGEST_TEXT: usize = 700;

// The beginning of a Wikipedia article, under CC BY-SA 4.0. Always show it with a link to the article.
#[derive(Clone, Debug, PartialEq)]
pub struct Article {
    pub title: String,
    pub text: String,
    pub url: String,
}

// The API reports its own failures in an answer that looks fine otherwise.
#[derive(Deserialize)]
struct Answer<T> {
    error: Option<Failure>,
    #[serde(flatten)]
    content: Option<T>,
}

#[derive(Deserialize)]
struct Failure {
    code: String,
}

#[derive(Deserialize)]
struct Matches {
    query: Query,
}

#[derive(Deserialize)]
struct Query {
    search: Vec<Match>,
}

#[derive(Deserialize)]
struct Match {
    title: String,
}

#[derive(Deserialize)]
struct Entities {
    entities: HashMap<String, Entity>,
}

#[derive(Deserialize)]
struct Entity {
    #[serde(default)]
    sitelinks: HashMap<String, SiteLink>,
}

#[derive(Deserialize)]
struct SiteLink {
    title: String,
    url: String,
}

#[derive(Deserialize)]
struct Summary {
    #[serde(rename = "type")]
    kind: String,
    title: String,
    #[serde(default)]
    extract: String,
}

impl VideoContext {
    // Nothing unless Wikidata names exactly one article for this very channel ID. Names are never compared.
    pub async fn article(&self, channel_id: &str) -> Result<Option<Article>> {
        ensure!(is_channel(channel_id), "this isn't a channel's ID");
        let article = self.articles.try_get_with_by_ref(channel_id, self.find_article(channel_id)).await;
        article.map_err(|error| anyhow!("{error:#}"))
    }

    async fn find_article(&self, channel_id: &str) -> Result<Option<Article>> {
        let search = format!("haswbstatement:P2397={channel_id}");
        let search = [("action", "query"), ("list", "search"), ("srsearch", &search), ("srlimit", "5"), ("srprop", "")];
        let matches: Matches = self.ask_wikidata(&search).await.context("looking for a channel on Wikidata")?;
        let ids: Vec<_> = matches.query.search.into_iter().map(|found| found.title).collect();
        if ids.is_empty() {
            return Ok(None);
        }
        let links = [
            ("action", "wbgetentities"),
            ("ids", &ids.join("|")),
            ("props", "sitelinks/urls"),
            ("sitefilter", WIKIPEDIA_ID),
        ];
        let found: Entities = self.ask_wikidata(&links).await.context("asking Wikidata for an article")?;
        let mut links = found.entities.into_values().filter_map(|mut entity| entity.sitelinks.remove(WIKIPEDIA_ID));
        // Two articles for one channel leave it open which one is right.
        let (Some(link), None) = (links.next(), links.next()) else { return Ok(None) };
        ensure!(link.url.starts_with(WIKIPEDIA), "Wikidata named another site");

        let mut address = Url::parse(WIKIPEDIA)?;
        if let Ok(mut path) = address.path_segments_mut() {
            path.extend(["api", "rest_v1", "page", "summary", &link.title]);
        }
        let summary: Option<Summary> = self.ask(address).await.context("asking Wikipedia for a summary")?;
        let Some(summary) = summary.filter(|summary| summary.kind == "standard") else { return Ok(None) };
        let title = plain(&summary.title, LONGEST_TITLE);
        let text = plain(&summary.extract, LONGEST_TEXT);
        Ok(title.zip(text).map(|(title, text)| Article { title, text, url: link.url }))
    }

    async fn ask_wikidata<T: DeserializeOwned>(&self, query: &[(&str, &str)]) -> Result<T> {
        let mut address = Url::parse(WIKIDATA)?;
        address.query_pairs_mut().extend_pairs(query).extend_pairs([("format", "json"), ("formatversion", "2")]);
        let answer: Answer<T> = self.ask(address).await?.context("there is no answer")?;
        if let Some(Failure { code }) = answer.error {
            bail!("Wikidata reported {code:?}");
        }
        answer.content.context("the answer is empty")
    }

    // Nothing if there is no such page.
    async fn ask<T: DeserializeOwned>(&self, address: Url) -> Result<Option<T>> {
        if self.paused_until.lock().is_some_and(|until| Instant::now() < until) {
            bail!("Wikimedia asked for fewer requests");
        }
        let request = self.client.get(address).header(USER_AGENT, CLIENT_NAME).header(ACCEPT, "application/json");
        let response = request.timeout(TIMEOUT).send().await.map_err(|error| error.without_url())?;
        match response.status() {
            StatusCode::NOT_FOUND => return Ok(None),
            StatusCode::TOO_MANY_REQUESTS => *self.paused_until.lock() = Some(Instant::now() + pause(&response)),
            _ => {}
        }
        let response = response.error_for_status().map_err(|error| error.without_url())?;
        Ok(Some(serde_json::from_slice(&body(response).await?)?))
    }
}

fn pause(response: &Response) -> Duration {
    let seconds = response.headers().get(RETRY_AFTER).and_then(|value| value.to_str().ok()?.parse().ok());
    seconds.map_or(SHORTEST_PAUSE, Duration::from_secs).clamp(SHORTEST_PAUSE, LONGEST_PAUSE)
}

fn is_channel(id: &str) -> bool {
    id.len() == 24
        && id.starts_with("UC")
        && id.bytes().all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
}

use std::collections::HashSet;
use std::fmt;
use std::sync::Arc;

use anyhow::{Context, Error};
use jiff::Timestamp;
use percent_encoding::{NON_ALPHANUMERIC, utf8_percent_encode};
use reqwest::header::{HeaderName, HeaderValue, USER_AGENT};
use reqwest::{Client, StatusCode, Url};
use serde::Deserialize;
use serde_json::Value;
use unicode_segmentation::UnicodeSegmentation;

use crate::link::{host, web};
use crate::{CLIENT_NAME, TIMEOUT, VideoContext, body, plain};

const SEARCH: &str = "https://factchecktools.googleapis.com/v1alpha1/claims:search";
const EXPLORER: &str = "https://toolbox.google.com/factcheck/explorer/search/";
const KEY_HEADER: HeaderName = HeaderName::from_static("x-goog-api-key");
const ASKED_FOR: &str = "20";
const MOST_CLAIMS: usize = 8;
const MOST_REVIEWS: usize = 3;
const LONGEST_QUERY: usize = 200;
const LONGEST_CLAIM: usize = 400;
const LONGEST_NAME: usize = 100;
const LONGEST_RATING: usize = 200;

// Too common to say what a text is about.
const COMMON: &[&str] = &[
    "about", "all", "and", "are", "but", "can", "did", "does", "for", "from", "had", "has", "have", "her", "his",
    "how", "its", "new", "news", "not", "official", "our", "out", "she", "that", "the", "their", "they", "this",
    "video", "was", "were", "what", "when", "where", "which", "who", "why", "will", "with", "you", "your",
];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Claim {
    pub text: String,
    pub claimant: Option<String>,
    pub reviews: Vec<Review>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Review {
    pub publisher: String,
    // In the publisher's own words.
    pub rating: Option<String>,
    // Reads like "Mar 5, 2024".
    pub date: Option<String>,
    pub url: String,
}

#[derive(Clone, Debug)]
pub enum Problem {
    WrongKey,
    // The key is limited to other APIs, apps or addresses.
    RestrictedKey,
    ApiIsOff,
    QuotaIsUsed,
    Other(Arc<Error>),
}

impl fmt::Display for Problem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::WrongKey => f.write_str("Google doesn't accept this key"),
            Self::RestrictedKey => f.write_str("the key's restrictions don't allow this search"),
            Self::ApiIsOff => f.write_str("the Fact Check Tools API isn't enabled for this key"),
            Self::QuotaIsUsed => f.write_str("the key's quota is used up"),
            Self::Other(error) => write!(f, "{error:#}"),
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Answer {
    #[serde(default)]
    claims: Vec<FoundClaim>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct FoundClaim {
    #[serde(default)]
    text: String,
    claimant: Option<String>,
    #[serde(default)]
    claim_review: Vec<FoundReview>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct FoundReview {
    #[serde(default)]
    publisher: Publisher,
    #[serde(default)]
    url: String,
    #[serde(default)]
    title: String,
    review_date: Option<String>,
    textual_rating: Option<String>,
}

#[derive(Default, Deserialize)]
struct Publisher {
    name: Option<String>,
}

// The same search on Google's own page.
pub fn explorer(query: &str) -> String {
    format!("{EXPLORER}{}", utf8_percent_encode(&shortened(query), NON_ALPHANUMERIC))
}

impl VideoContext {
    // Published fact-checks that share enough words with `query`. They are about its topic, not about a video.
    pub async fn fact_checks(&self, query: &str, key: &str) -> Result<Vec<Claim>, Problem> {
        let query = shortened(query);
        if query.is_empty() {
            return Ok(Vec::new());
        }
        let claims = self.claims.try_get_with_by_ref(&query, search(&self.direct, &query, key)).await;
        claims.map_err(|problem| Problem::clone(&problem))
    }
}

async fn search(client: &Client, query: &str, key: &str) -> Result<Vec<Claim>, Problem> {
    let mut key = HeaderValue::from_str(key).map_err(|_| Problem::WrongKey)?;
    key.set_sensitive(true);
    let answer = async {
        let mut address = Url::parse(SEARCH)?;
        address.query_pairs_mut().append_pair("query", query).append_pair("pageSize", ASKED_FOR);
        let request = client.get(address).header(USER_AGENT, CLIENT_NAME).header(KEY_HEADER, key).timeout(TIMEOUT);
        let response = request.send().await.map_err(|error| error.without_url())?;
        Ok((response.status(), body(response).await?))
    };
    let (status, body) = answer
        .await
        .map_err(|error: Error| Problem::Other(Arc::new(error.context("asking Google for fact-checks"))))?;
    if !status.is_success() {
        return Err(problem(status, &body));
    }
    let answer = serde_json::from_slice::<Answer>(&body).context("reading Google's fact-checks");
    let answer = answer.map_err(|error| Problem::Other(Arc::new(error)))?;
    let wanted = words(query);
    let is_close = |claim: &FoundClaim| {
        let mut found = words(&claim.text);
        claim.claim_review.iter().for_each(|review| found.extend(words(&review.title)));
        is_about(&wanted, &found)
    };
    Ok(answer.claims.into_iter().filter(is_close).filter_map(Claim::read).take(MOST_CLAIMS).collect())
}

fn problem(status: StatusCode, body: &[u8]) -> Problem {
    let answer: Value = serde_json::from_slice(body).unwrap_or_default();
    let details = answer["error"]["details"].as_array().map_or(&[][..], Vec::as_slice);
    let reason = details.iter().find_map(|detail| detail["reason"].as_str());
    match reason {
        Some("API_KEY_INVALID") => Problem::WrongKey,
        Some("SERVICE_DISABLED") => Problem::ApiIsOff,
        Some("RATE_LIMIT_EXCEEDED" | "RESOURCE_QUOTA_EXCEEDED") => Problem::QuotaIsUsed,
        Some(reason) if reason.starts_with("API_KEY_") && reason.ends_with("_BLOCKED") => Problem::RestrictedKey,
        _ if status == StatusCode::TOO_MANY_REQUESTS => Problem::QuotaIsUsed,
        _ if status == StatusCode::UNAUTHORIZED => Problem::WrongKey,
        _ => Problem::Other(Arc::new(Error::msg(format!("Google answered the search with {status}")))),
    }
}

impl Claim {
    fn read(found: FoundClaim) -> Option<Self> {
        let reviews: Vec<_> = found.claim_review.into_iter().filter_map(Review::read).take(MOST_REVIEWS).collect();
        Some(Self {
            text: plain(&found.text, LONGEST_CLAIM)?,
            claimant: found.claimant.and_then(|claimant| plain(&claimant, LONGEST_NAME)),
            reviews: Some(reviews).filter(|reviews| !reviews.is_empty())?,
        })
    }
}

impl Review {
    fn read(found: FoundReview) -> Option<Self> {
        let url = web(&found.url)?;
        let name = found.publisher.name.and_then(|name| plain(&name, LONGEST_NAME));
        let date = found.review_date.and_then(|date| date.parse::<Timestamp>().ok());
        Some(Self {
            publisher: name.unwrap_or_else(|| host(&url).to_owned()),
            rating: found.textual_rating.and_then(|rating| plain(&rating, LONGEST_RATING)),
            date: date.map(|date| date.strftime("%b %-d, %Y").to_string()),
            url: url.into(),
        })
    }
}

fn shortened(query: &str) -> String {
    query.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(LONGEST_QUERY).collect()
}

fn words(text: &str) -> HashSet<String> {
    let words = text.unicode_words().map(str::to_lowercase);
    // Short words say little, except in languages where one or two letters are a whole word.
    let words = words.filter(|word| (word.len() > 2 || !word.is_ascii()) && !COMMON.contains(&word.as_str()));
    words.map(|word| word.strip_suffix('s').filter(|word| word.len() > 2).map(str::to_owned).unwrap_or(word)).collect()
}

fn is_about(wanted: &HashSet<String>, found: &HashSet<String>) -> bool {
    let shared = wanted.intersection(found).count();
    shared >= wanted.len().min(2) && shared > 0 && shared * 4 >= wanted.len()
}

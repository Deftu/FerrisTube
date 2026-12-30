use std::ops::Range;
use std::sync::Arc;

use serde_json::Value;
use url::Url;

use crate::json::{array, number, text};
use crate::posts::PostLink;
use crate::shorts::ShortLink;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct RichText {
    pub text: Arc<str>,
    // Byte ranges of `text`, in order and never overlapping.
    pub links: Arc<[Link]>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Link {
    pub range: Range<usize>,
    pub target: Target,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Target {
    Web(String),
    // `start` is in seconds.
    Video { video_id: String, start: f64 },
    Short(ShortLink),
    Channel(String),
    Post(PostLink),
    Search(String),
}

impl RichText {
    pub(crate) fn read(value: &Value) -> Self {
        if let Some(content) = value["content"].as_str() {
            return Self {
                text: content.into(),
                links: attributed_links(content, array(&value["commandRuns"])).into(),
            };
        }
        if let Some(runs) = value["runs"].as_array() {
            return from_runs(runs);
        }
        Self { text: text(value).unwrap_or_default().into(), links: Arc::default() }
    }
}

fn from_runs(runs: &[Value]) -> RichText {
    let mut text = String::new();
    let mut links = Vec::new();
    for run in runs {
        // One of YouTube's own emoji shows its name.
        let part = run["text"].as_str().or_else(|| run["emoji"]["shortcuts"][0].as_str());
        let Some(part) = part.filter(|part| !part.is_empty()) else { continue };
        let start = text.len();
        text.push_str(part);
        if let Some(target) = target(&run["navigationEndpoint"], part) {
            links.push(Link { range: start..text.len(), target });
        }
    }
    RichText { text: text.into(), links: links.into() }
}

fn attributed_links(content: &str, runs: &[Value]) -> Vec<Link> {
    if runs.is_empty() {
        return Vec::new();
    }
    // YouTube counts in UTF-16 units. The second half of a surrogate pair has no byte offset.
    let mut offsets = Vec::with_capacity(content.len() + 1);
    for (offset, character) in content.char_indices() {
        offsets.push(Some(offset));
        if character.len_utf16() == 2 {
            offsets.push(None);
        }
    }
    offsets.push(Some(content.len()));
    let offset = |units: u64| offsets.get(usize::try_from(units).ok()?).copied().flatten();

    let mut links: Vec<_> = runs
        .iter()
        .filter_map(|run| {
            let first = run["startIndex"].as_u64()?;
            let range = offset(first)?..offset(first.checked_add(run["length"].as_u64()?)?)?;
            let label = content.get(range.clone()).filter(|label| !label.is_empty())?;
            Some(Link { target: target(&run["onTap"]["innertubeCommand"], label)?, range })
        })
        .collect();
    links.sort_by_key(|link| link.range.start);
    let mut end = 0;
    links.retain(|link| {
        let is_free = link.range.start >= end;
        if is_free {
            end = link.range.end;
        }
        is_free
    });
    links
}

pub(crate) fn target(command: &Value, label: &str) -> Option<Target> {
    if let Some(short) = ShortLink::read(&command["reelWatchEndpoint"]) {
        return Some(Target::Short(short));
    }
    let endpoint = &command["watchEndpoint"];
    if let Some(video_id) = endpoint["videoId"].as_str() {
        let start = number(&endpoint["startTimeSeconds"]).filter(|start| start.is_finite()).unwrap_or(0.0).max(0.0);
        return Some(Target::Video { video_id: video_id.to_owned(), start });
    }
    if let Some(post) = PostLink::read(command) {
        return Some(Target::Post(post));
    }
    match command["browseEndpoint"]["browseId"].as_str() {
        Some(id) if id.starts_with("UC") => return Some(Target::Channel(id.to_owned())),
        _ => {}
    }
    let url = command["urlEndpoint"]["url"]
        .as_str()
        .or_else(|| command["commandMetadata"]["webCommandMetadata"]["url"].as_str());
    if url.is_none() && command["browseEndpoint"]["browseId"] == "FEhashtag" {
        return Some(Target::Search(label.trim().to_owned()));
    }
    web_address(url?).map(Target::Web)
}

fn web_address(url: &str) -> Option<String> {
    let mut url = Url::parse("https://www.youtube.com").ok()?.join(url).ok()?;
    if matches!(url.host_str(), Some("www.youtube.com" | "youtube.com")) && url.path() == "/redirect" {
        let (_, address) = url.query_pairs().find(|(name, _)| name == "q")?;
        url = Url::parse(&address).ok()?;
    }
    matches!(url.scheme(), "http" | "https").then(|| url.into())
}

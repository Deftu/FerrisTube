use ferristube_innertube::{Link, RichText, Target};
use serde::{Deserialize, Serialize};
use url::Url;

const SITE: &str = "https://www.youtube.com";

// A text with links in it.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct LinkedText {
    pub text: String,
    // In order and never overlapping.
    pub links: Vec<TextLink>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TextLink {
    // Bytes of the text.
    pub start: usize,
    pub end: usize,
    pub url: String,
}

impl LinkedText {
    pub fn is_empty(&self) -> bool {
        self.text.is_empty()
    }

    // Links from a file can have any numbers and addresses in them.
    pub(crate) fn check(&mut self) {
        let Self { text, links } = self;
        let mut last = 0;
        links.retain(|link| {
            let is_right = link.start >= last && text.get(link.start..link.end).is_some_and(|part| !part.is_empty());
            let is_kept = is_right && is_web(&link.url);
            if is_kept {
                last = link.end;
            }
            is_kept
        });
    }
}

impl From<&RichText> for LinkedText {
    fn from(rich: &RichText) -> Self {
        let link = |link: &Link| TextLink { start: link.range.start, end: link.range.end, url: address(&link.target) };
        Self { text: rich.text.as_ref().to_owned(), links: rich.links.iter().map(link).collect() }
    }
}

impl From<&LinkedText> for RichText {
    fn from(saved: &LinkedText) -> Self {
        let link = |link: &TextLink| Link { range: link.start..link.end, target: Target::Web(link.url.clone()) };
        Self { text: saved.text.as_str().into(), links: saved.links.iter().map(link).collect(), ..Self::default() }
    }
}

pub fn is_web(address: &str) -> bool {
    Url::parse(address).is_ok_and(|url| matches!(url.scheme(), "http" | "https") && url.has_host())
}

// The page on the website.
pub fn address(target: &Target) -> String {
    match target {
        Target::Web(url) => url.clone(),
        Target::Video { video_id, start } if *start >= 1.0 => format!("{SITE}/watch?v={video_id}&t={}s", *start as u64),
        Target::Video { video_id, .. } => video_address(video_id),
        Target::Short(short) => format!("{SITE}/shorts/{}", short.video_id),
        Target::Channel(id) => channel_address(id),
        Target::Post(post) => post.url(),
        Target::Search(words) => Url::parse_with_params(&format!("{SITE}/results"), [("search_query", words)])
            .map_or_else(|_| SITE.to_owned(), Into::into),
    }
}

pub fn video_address(id: &str) -> String {
    format!("{SITE}/watch?v={id}")
}

pub fn channel_address(id: &str) -> String {
    format!("{SITE}/channel/{id}")
}

pub fn playlist_address(id: &str) -> String {
    format!("{SITE}/playlist?list={id}")
}

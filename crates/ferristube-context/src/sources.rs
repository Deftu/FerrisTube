use std::collections::HashSet;
use std::ops::Range;

use crate::link::{host, is_under, web};
use crate::plain;

const MOST: usize = 60;
const LONGEST_NAME: usize = 120;
const LONGEST_HEADING: usize = 40;

const REFERENCE_HEADINGS: &[&str] = &[
    "source",
    "sources",
    "reference",
    "references",
    "citations",
    "bibliography",
    "further reading",
    "studies",
    "works cited",
];

// Where research and public records are published.
const REFERENCE_SITES: &[&str] = &[
    "arxiv.org",
    "biorxiv.org",
    "britannica.com",
    "doi.org",
    "edu",
    "europa.eu",
    "gov",
    "gov.uk",
    "jstor.org",
    "medrxiv.org",
    "nature.com",
    "ourworldindata.org",
    "pubmed.ncbi.nlm.nih.gov",
    "science.org",
    "sciencedirect.com",
    "ssrn.com",
    "un.org",
    "who.int",
    "wikipedia.org",
];

// Profiles, shops and ways to pay a creator.
const CREATOR_SITES: &[&str] = &[
    "amzn.to",
    "bandcamp.com",
    "beacons.ai",
    "bsky.app",
    "buymeacoffee.com",
    "cash.app",
    "discord.com",
    "discord.gg",
    "etsy.com",
    "facebook.com",
    "geni.us",
    "gofundme.com",
    "gumroad.com",
    "instagram.com",
    "ko-fi.com",
    "linktr.ee",
    "myshopify.com",
    "nebula.tv",
    "patreon.com",
    "paypal.com",
    "paypal.me",
    "snapchat.com",
    "soundcloud.com",
    "spotify.com",
    "teespring.com",
    "threads.net",
    "tiktok.com",
    "twitch.tv",
    "twitter.com",
    "venmo.com",
    "x.com",
];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Source {
    pub name: String,
    pub host: String,
    pub url: String,
}

// The links in a description. What can't be told apart with some certainty is in `other`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Sources {
    pub references: Vec<Source>,
    pub creator: Vec<Source>,
    pub other: Vec<Source>,
}

impl Sources {
    // `links` are byte ranges of the description with their addresses, in order. `own` are the addresses
    // on the channel's page.
    pub fn read<'a>(
        description: &str,
        links: impl Iterator<Item = (Range<usize>, &'a str)>,
        own: impl Iterator<Item = &'a str>,
    ) -> Self {
        let own: HashSet<_> = own.filter_map(web).map(|url| host(&url).to_owned()).collect();
        let mut sources = Self::default();
        let mut seen = HashSet::new();
        for (range, address) in links {
            let Some(url) = web(address) else { continue };
            if seen.len() >= MOST {
                break;
            }
            if !seen.insert(url.clone()) {
                continue;
            }
            let (Some(before), Some(label)) = (description.get(..range.start), description.get(range)) else {
                continue;
            };
            let host = host(&url).to_owned();
            let list = if is_below_reference_heading(before) {
                &mut sources.references
            } else if own.contains(&host) || is_one_of(&host, CREATOR_SITES) {
                &mut sources.creator
            } else if is_one_of(&host, REFERENCE_SITES) {
                &mut sources.references
            } else {
                &mut sources.other
            };
            let name = name(before, label, &url[..]).unwrap_or_else(|| host.clone());
            list.push(Source { name, host, url: url.into() });
        }
        sources
    }

    pub fn is_empty(&self) -> bool {
        self.references.is_empty() && self.creator.is_empty() && self.other.is_empty()
    }
}

fn is_one_of(host: &str, sites: &[&str]) -> bool {
    sites.iter().any(|site| is_under(host, site))
}

// "My second channel: https://…" is named by its text, and a bare address by itself.
fn name(before: &str, label: &str, address: &str) -> Option<String> {
    let line = before.rsplit('\n').next().unwrap_or_default();
    // Another link in the same line has taken the text before it.
    let own = line
        .rsplit_once("://")
        .map_or(line, |(_, rest)| rest.split_once(char::is_whitespace).map_or("", |rest| rest.1));
    let own = own.trim_matches(|letter: char| {
        !letter.is_alphanumeric() && !matches!(letter, '(' | ')' | '"' | '”' | '“' | '?' | '!')
    });
    if own.chars().any(char::is_alphabetic) {
        return plain(own, LONGEST_NAME);
    }
    let is_address = label.contains("://") || label.ends_with("...") || label.starts_with("www.");
    let label = if is_address { address.trim_start_matches("https://").trim_start_matches("www.") } else { label };
    plain(label.trim_end_matches('/'), LONGEST_NAME)
}

// The heading counts for every line up to the next empty one.
fn is_below_reference_heading(before: &str) -> bool {
    let mut lines = before.rsplit('\n');
    // The line with the link itself can start with "Source:".
    let start = lines.next().unwrap_or_default();
    if start.split_once(':').is_some_and(|(heading, _)| is_reference_heading(heading)) {
        return true;
    }
    let mut gap = false;
    for line in lines {
        let line = line.trim();
        if line.is_empty() {
            // One empty line right below the heading is common.
            if gap {
                return false;
            }
            gap = true;
            continue;
        }
        if is_reference_heading(line) {
            return true;
        }
        if gap {
            return false;
        }
    }
    false
}

fn is_reference_heading(line: &str) -> bool {
    if line.len() > LONGEST_HEADING {
        return false;
    }
    let words = line.trim_matches(|letter: char| !letter.is_alphanumeric()).to_lowercase();
    REFERENCE_HEADINGS.iter().any(|heading| words == *heading)
}

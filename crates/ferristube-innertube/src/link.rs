use percent_encoding::percent_decode_str;
use url::Url;

use crate::explore::{ExplorePage, Topic};
use crate::feed::FeedKind;
use crate::posts::PostLink;

// A page that the app can show, taken from its address.
#[derive(Clone, Debug, PartialEq)]
pub enum PageLink {
    // `start` is in seconds.
    Video { id: String, start: f64, playlist: Option<String>, comment: Option<String> },
    Short(String),
    // For `YouTube::clip`.
    Clip(String),
    Playlist(String),
    // An id, or what follows youtube.com/ in the address, like "@name" or "c/name".
    Channel(String),
    Post(PostLink),
    Search(String),
    Feed(FeedKind),
    Explore(ExplorePage),
    // `params` say which of a channel's tabs it is.
    ChannelTab { id: String, params: String },
    // Every channel that the person subscribes to.
    AllSubscriptions,
}

// Pages of a channel that only the website has.
const ONLY_ON_WEBSITE: &[&str] = &["join", "store"];

pub fn page_link(input: &str) -> Option<PageLink> {
    let url = address(input)?;
    let mut path = url.path_segments()?.filter(|part| !part.is_empty());
    let host = host(&url)?;
    let Some(first) = path.next() else { return (host == "youtube.com").then_some(PageLink::Feed(FeedKind::Home)) };
    let is_only_on_website = |page: Option<&str>| page.is_some_and(|page| ONLY_ON_WEBSITE.contains(&page));
    let is_site = host == "youtube.com";
    match host {
        "youtu.be" => video(first, &url),
        "youtube.com" | "music.youtube.com" | "youtube-nocookie.com" => match first {
            "watch" => match query(&url, "v") {
                Some(id) => video(&id, &url),
                None => query(&url, "list").map(PageLink::Playlist),
            },
            "embed" if url.path().ends_with("/videoseries") => query(&url, "list").map(PageLink::Playlist),
            "shorts" => path.next().filter(|id| is_id(id)).map(|id| PageLink::Short(id.to_owned())),
            "live" if is_site && url.path().trim_end_matches('/') == "/live" => Some(explore(Topic::Live, &url)),
            "live" | "embed" | "v" => video(path.next()?, &url),
            "playlist" => query(&url, "list").map(PageLink::Playlist),
            "clip" if is_site => path.next().filter(|id| is_post_id(id)).map(|id| PageLink::Clip(id.to_owned())),
            "post" if is_site => {
                path.next().filter(|id| is_post_id(id)).map(|id| PageLink::Post(PostLink::from_id(id)))
            }
            "results" => query(&url, "search_query").map(PageLink::Search),
            "hashtag" => {
                let tag = path.next().and_then(decoded).filter(|tag| !tag.is_empty())?;
                Some(PageLink::Explore(ExplorePage::hashtag(&tag, path.next() == Some("shorts"))))
            }
            "feed" => match path.next()? {
                "subscriptions" => Some(PageLink::Feed(FeedKind::Subscriptions)),
                "history" => Some(PageLink::Feed(FeedKind::History)),
                "you" | "library" => Some(PageLink::Feed(FeedKind::You)),
                "channels" => Some(PageLink::AllSubscriptions),
                "playlists" => Some(PageLink::Feed(FeedKind::Playlists)),
                "charts" | "hype" => Some(explore(Topic::Charts, &url)),
                _ => None,
            },
            "channel" | "c" | "user" => {
                let name = path.next().and_then(decoded)?;
                if let Some(topic) = Topic::of(&name).filter(|_| first == "channel") {
                    let has_more = path.next().is_some();
                    return Some(if has_more {
                        explore(topic, &url)
                    } else {
                        PageLink::Explore(ExplorePage::of_topic(topic))
                    });
                }
                let name = if first == "channel" { name } else { format!("{first}/{name}") };
                if let Some(post) = post_of_channel(path.clone().next(), &url) {
                    return Some(post);
                }
                (!is_only_on_website(path.next())).then_some(PageLink::Channel(name))
            }
            "gaming" if is_site => Some(explore(Topic::Gaming, &url)),
            "podcasts" if is_site => Some(explore(Topic::Podcasts, &url)),
            "music" if is_site => Some(explore(Topic::Music, &url)),
            "channel_memberships" if is_site => Some(explore(Topic::Memberships, &url)),
            _ => {
                let handle = decoded(first).filter(|handle| handle.starts_with('@'))?;
                if let Some(post) = post_of_channel(path.clone().next(), &url) {
                    return Some(post);
                }
                (!is_only_on_website(path.next())).then_some(PageLink::Channel(handle))
            }
        },
        _ => None,
    }
}

// How the website wrote links to a post before posts had pages of their own.
fn post_of_channel(tab: Option<&str>, url: &Url) -> Option<PageLink> {
    matches!(tab, Some("community" | "posts"))
        .then(|| query(url, "lb"))?
        .filter(|id| is_post_id(id))
        .map(|id| PageLink::Post(PostLink::from_id(id)))
}

fn is_post_id(text: &str) -> bool {
    text.starts_with("Ug") && text.bytes().all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
}

fn explore(topic: Topic, url: &Url) -> PageLink {
    let path = url.path().trim_matches('/');
    let address = match url.query() {
        Some(query) => format!("{path}?{query}"),
        None => path.to_owned(),
    };
    PageLink::Explore(ExplorePage::at(topic, &address))
}

fn decoded(part: &str) -> Option<String> {
    percent_decode_str(part).decode_utf8().ok().map(Into::into)
}

// Takes a link to a video, or only its id.
pub fn video_id(input: &str) -> Option<String> {
    let input = input.trim();
    if is_id(input) {
        return Some(input.to_owned());
    }
    match page_link(input)? {
        PageLink::Video { id, .. } | PageLink::Short(id) => Some(id),
        _ => None,
    }
}

fn address(input: &str) -> Option<Url> {
    let input = input.trim();
    if input.contains(char::is_whitespace) || !input.contains('/') {
        return None;
    }
    Url::parse(input).or_else(|_| Url::parse(&format!("https://{input}"))).ok()
}

fn host(url: &Url) -> Option<&str> {
    let host = url.host_str()?;
    Some(["www.", "m."].into_iter().find_map(|prefix| host.strip_prefix(prefix)).unwrap_or(host))
}

fn video(id: &str, url: &Url) -> Option<PageLink> {
    let start = query(url, "t").or_else(|| query(url, "start")).and_then(|time| seconds(&time)).unwrap_or(0.0);
    let (playlist, comment) = (query(url, "list"), query(url, "lc"));
    is_id(id).then(|| PageLink::Video { id: id.to_owned(), start, playlist, comment })
}

fn query(url: &Url, name: &str) -> Option<String> {
    url.query_pairs()
        .find(|(key, _)| key == name)
        .map(|(_, value)| value.into_owned())
        .filter(|value| !value.is_empty())
}

// Reads "90", "90s" and "1h2m3s".
fn seconds(time: &str) -> Option<f64> {
    let mut total = 0_u32;
    let mut number = 0_u32;
    for letter in time.chars() {
        let unit = match letter {
            'h' => 3600,
            'm' => 60,
            's' => 1,
            _ => {
                number = number.checked_mul(10)?.checked_add(letter.to_digit(10)?)?;
                continue;
            }
        };
        total = total.checked_add(number.checked_mul(unit)?)?;
        number = 0;
    }
    total.checked_add(number).map(f64::from)
}

pub(crate) fn is_id(text: &str) -> bool {
    text.len() == 11 && text.bytes().all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
}

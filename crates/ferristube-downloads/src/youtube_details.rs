use ferristube_innertube::{
    Album, Channel, Collaborator, DescriptionSection, EndElement, EndTarget, Player, SubjectEntry, Subjects,
    VideoFacts, Watch,
};
use jiff::Timestamp;
use jiff::civil::Date;

use crate::info::{Broadcast, Chapter, Creator, EndCard, Info, Previews, Subject, SubjectList};
use crate::linked_text::{address, channel_address, playlist_address, video_address};
use crate::picture::Picture;
use crate::site::Details;

// A video of several hours has this many in the size that the player shows.
const MAX_SHEETS: usize = 150;

pub fn read_details(page: Watch, facts: VideoFacts, player: &Player, missing: Vec<String>) -> Details {
    let day = facts.published.as_deref().and_then(|time| time.get(..10)?.parse::<Date>().ok());
    let day = day.or_else(|| written_day(page.exact_date.as_deref()?));
    let time = |time: Option<String>| time.and_then(|time| time.parse::<Timestamp>().ok());
    let chapters = page.chapters.into_iter().map(|chapter| Chapter {
        title: chapter.title,
        start: chapter.start,
        picture: chapter.thumbnail.map(Picture::at),
    });
    let storyboard = player.storyboard.as_ref().and_then(|storyboard| storyboard.largest(MAX_SHEETS));
    let info = Info {
        asked: Some(Timestamp::now()),
        description: (&page.description).into(),
        hashtags: (&page.hashtags).into(),
        published: day,
        // "19 years ago" would soon be wrong.
        date: page.exact_date.or_else(|| Some(day?.strftime("%b %-d, %Y").to_string())),
        view_count: facts.views.or_else(|| digits(page.exact_views.as_deref()?)),
        views: page.views,
        exact_views: page.exact_views,
        likes: page.likes.filter(|likes| likes.contains(char::is_numeric)),
        like_count: facts.likes,
        credit: page.channel.credit.clone(),
        channels: creators(&page.channel, facts.handle),
        category: facts.category,
        keywords: facts.keywords,
        chapters: chapters.collect(),
        broadcast: facts.broadcast.map(|broadcast| Broadcast {
            is_premiere: broadcast.is_premiere,
            started: time(broadcast.started),
            ended: time(broadcast.ended),
        }),
        is_age_limited: facts.is_age_limited,
        language: language(player),
        replays: page.most_replayed.map(Into::into),
        previews: storyboard.map(Previews::from),
        end_cards: player.end_screen.iter().map(Into::into).collect(),
        subjects: page.sections.into_iter().filter_map(subjects).collect(),
        ..Info::default()
    };
    Details {
        title: page.title,
        channel: page.channel.name,
        channel_id: page.channel.id,
        info,
        comments: page.comments,
        missing,
    }
}

// Reads "Mar 5, 2007" and "Premiered Mar 5, 2007".
fn written_day(text: &str) -> Option<Date> {
    let start = text.rmatch_indices(' ').nth(2).map_or(0, |(space, _)| space + 1);
    Date::strptime("%b %d, %Y", text.get(start..)?).ok()
}

// Reads "2,862,645,959 views", whatever stands between the digits.
fn digits(text: &str) -> Option<u64> {
    text.chars().filter(char::is_ascii_digit).collect::<String>().parse().ok()
}

fn creators(channel: &Channel, handle: Option<String>) -> Vec<Creator> {
    if channel.collaborators.is_empty() {
        return vec![Creator {
            id: channel.id.clone(),
            name: channel.name.clone(),
            handle,
            subscribers: channel.subscribers.clone(),
            is_verified: channel.is_verified,
            picture: channel.avatar.clone().map(Picture::at),
        }];
    }
    let read = |channel: &Collaborator| {
        let details = channel.details.as_deref().unwrap_or_default();
        let is_handle = |part: &&str| part.starts_with('@');
        let part = |part: Option<&str>| part.map(str::to_owned);
        Creator {
            id: channel.id.clone(),
            name: channel.name.clone(),
            handle: part(details.split(" • ").find(is_handle)),
            subscribers: part(details.split(" • ").find(|part| !part.is_empty() && !is_handle(part))),
            is_verified: channel.is_verified,
            picture: channel.avatar.clone().map(Picture::at),
        }
    };
    channel.collaborators.iter().map(read).collect()
}

// The one of the original audio, or else the one that YouTube recognized for its captions.
fn language(player: &Player) -> Option<String> {
    let original = player.audio_tracks.iter().find(|track| track.is_original);
    let original = original.and_then(|track| Some(track.id.split_once('.')?.0.to_owned()));
    let recognized = || player.captions.tracks.iter().find(|track| track.is_auto_generated);
    original.or_else(|| recognized().map(|track| track.language.clone())).filter(|language| !language.is_empty())
}

fn subjects(section: DescriptionSection) -> Option<SubjectList> {
    match section {
        DescriptionSection::Subjects(Subjects { title, subtitle, entries, .. }) => {
            Some(SubjectList { title, subtitle, entries: entries.into_iter().map(Into::into).collect() })
        }
        DescriptionSection::Album(Album { label, title, artist, picture, target }) => Some(SubjectList {
            title: label.unwrap_or_else(|| "Album".into()),
            subtitle: None,
            entries: vec![Subject {
                title,
                subtitle: artist,
                detail: None,
                url: Some(address(&target)),
                picture: picture.map(Picture::at),
            }],
        }),
        _ => None,
    }
}

impl From<SubjectEntry> for Subject {
    fn from(entry: SubjectEntry) -> Self {
        Self {
            title: entry.title,
            subtitle: entry.subtitle,
            detail: entry.detail,
            url: entry.target.as_ref().map(address),
            picture: entry.picture.map(Picture::at),
        }
    }
}

impl From<&EndElement> for EndCard {
    fn from(element: &EndElement) -> Self {
        let url = match &element.target {
            EndTarget::Video(id) => video_address(id),
            EndTarget::Playlist { id, .. } => playlist_address(id),
            EndTarget::Channel { id, .. } => channel_address(id),
            EndTarget::Link(url) => url.clone(),
        };
        Self {
            title: element.title.clone(),
            details: element.details.clone(),
            start: element.start,
            end: element.end,
            url: Some(url),
        }
    }
}

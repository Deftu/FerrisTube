use std::borrow::Cow;

use discord_rich_presence::activity::{Activity, ActivityType, Assets, Button, StatusDisplayType, Timestamps};

use crate::{Choices, Line};

// Discord refuses the whole status if a text is longer, or has only one letter.
const LONGEST: usize = 128;
const SHORTEST: usize = 2;
const FILLER: char = '\u{200b}';

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Watching {
    pub video_id: String,
    pub title: String,
    pub channel: String,
    pub channel_id: String,
    // In milliseconds since 1970, as if it had played without a break. Discord draws the progress between them.
    pub started: i64,
    pub ends: Option<i64>,
}

impl Watching {
    pub(crate) fn activity<'a>(&'a self, choices: &'a Choices) -> Activity<'a> {
        let mut activity = Activity::new().activity_type(ActivityType::Watching);
        if let Some(name) = &choices.name {
            activity = activity.name(fitting(name));
        }
        if !choices.shows_video {
            return activity.status_display_type(StatusDisplayType::Name);
        }
        let video = format!("https://www.youtube.com/watch?v={}", self.video_id);
        let timestamps = Timestamps::new().start(self.started);
        let picture = format!("https://i.ytimg.com/vi/{}/hqdefault.jpg", self.video_id);
        let mut activity = activity
            .status_display_type(match choices.line {
                Line::Channel if !self.channel.is_empty() => StatusDisplayType::State,
                Line::Video | Line::Channel => StatusDisplayType::Details,
                Line::Name => StatusDisplayType::Name,
            })
            .details(fitting(&self.title))
            .timestamps(self.ends.map_or(timestamps.clone(), |ends| timestamps.end(ends)))
            .assets(Assets::new().large_image(picture).large_url(video.clone()));
        if !self.channel.is_empty() {
            activity = activity.state(fitting(&self.channel));
        }
        if !self.channel_id.is_empty() {
            activity = activity.state_url(format!("https://www.youtube.com/channel/{}", self.channel_id));
        }
        if choices.has_button {
            activity = activity.buttons(vec![Button::new("Watch on YouTube", video.clone())]);
        }
        activity.details_url(video)
    }
}

fn fitting(text: &str) -> Cow<'_, str> {
    let text = text.trim();
    let length = text.encode_utf16().count();
    if length < SHORTEST {
        return text.chars().chain([FILLER; SHORTEST]).collect::<String>().into();
    }
    if length <= LONGEST {
        return text.into();
    }
    let mut left = LONGEST - 1;
    let mut short: String = text
        .chars()
        .take_while(|letter| {
            let fits = letter.len_utf16() <= left;
            left = left.saturating_sub(letter.len_utf16());
            fits
        })
        .collect();
    short.push('…');
    short.into()
}

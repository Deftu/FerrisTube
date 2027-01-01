use ferristube_backend::{Word, word};
use gpui::{App, SharedString};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ListName {
    WatchLater,
    Subscriptions,
}

impl ListName {
    pub fn title(self) -> &'static str {
        match self {
            Self::WatchLater => "Watch later",
            Self::Subscriptions => "Subscriptions",
        }
    }

    pub fn name(self, cx: &App) -> SharedString {
        match self {
            Self::WatchLater => word(Word::WatchLater, cx),
            Self::Subscriptions => word(Word::Subscriptions, cx),
        }
    }

    // "1 video", "1,234 channels"
    pub fn count(self, count: usize) -> String {
        let name = match (self, count) {
            (Self::WatchLater, 1) => "video",
            (Self::WatchLater, _) => "videos",
            (Self::Subscriptions, 1) => "channel",
            (Self::Subscriptions, _) => "channels",
        };
        format!("{} {name}", grouped(count))
    }

    pub fn empty(self) -> &'static str {
        match self {
            Self::WatchLater => "No videos in Watch later",
            Self::Subscriptions => "You aren't subscribed to any channels",
        }
    }

    pub fn no_match(self) -> &'static str {
        match self {
            Self::WatchLater => "No videos match your filters",
            Self::Subscriptions => "No channels match your filters",
        }
    }

    pub fn remove(self) -> &'static str {
        match self {
            Self::WatchLater => "Remove",
            Self::Subscriptions => "Unsubscribe",
        }
    }
}

pub fn grouped(number: usize) -> String {
    let digits = number.to_string();
    let mut text = String::with_capacity(digits.len() + digits.len() / 3);
    for (index, digit) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index).is_multiple_of(3) {
            text.push(',');
        }
        text.push(digit);
    }
    text
}

// "45 minutes", "6 hours 20 minutes", "41 hours"
pub fn duration(seconds: u64) -> String {
    let count = |count: u64, name: &str| {
        let s = if count == 1 { "" } else { "s" };
        format!("{} {name}{s}", grouped(count as usize))
    };
    if seconds < 60 {
        return count(seconds, "second");
    }
    let minutes = (seconds + 30) / 60;
    match (minutes / 60, minutes % 60) {
        (0, minutes) => count(minutes, "minute"),
        (hours, 0) => count(hours, "hour"),
        (hours, minutes) if hours < 10 => format!("{} {}", count(hours, "hour"), count(minutes, "minute")),
        (hours, minutes) => count(hours + u64::from(minutes >= 30), "hour"),
    }
}

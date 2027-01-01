use std::collections::HashMap;
use std::path::PathBuf;

pub use ferristube_innertube::Word;
use ferristube_innertube::Words;
use gpui::{App, Global, SharedString};

use crate::backend::Backend;
use crate::files::{read_file, write_file};

// What YouTube calls the things that the app has too. Whoever keeps one of them observes this.
#[derive(Default)]
pub struct KnownWords(HashMap<Word, SharedString>);

impl Global for KnownWords {}

impl KnownWords {
    // The file is what the next start begins with.
    pub fn start(file: PathBuf, cx: &mut App) {
        let backend = cx.global::<Backend>().clone();
        match read_file(&file) {
            Ok(words) => backend.youtube.recall_words(words),
            Err(error) => log::warn!("YouTube's words can't be read: {error:#}"),
        }
        let mut learnt = backend.youtube.words();
        cx.set_global(Self::from(&*learnt.borrow_and_update()));
        cx.spawn(async move |cx| {
            let mut asked = None;
            loop {
                let words = learnt.borrow().clone();
                if words.lacks_guide() && asked.as_deref() != Some(words.language()) {
                    asked = Some(words.language().to_owned());
                    let youtube = backend.youtube.clone();
                    backend.forget(async move { youtube.guide().await.map(drop) });
                }
                if learnt.changed().await.is_err() {
                    return;
                }
                let words = learnt.borrow_and_update().clone();
                cx.update(|cx| {
                    cx.set_global(Self::from(&words));
                    cx.refresh_windows();
                });
                let file = file.clone();
                if let Err(error) = backend.run_blocking(move || write_file(&file, &words)).await {
                    log::warn!("YouTube's words can't be kept: {error:#}");
                }
            }
        })
        .detach();
    }
}

impl From<&Words> for KnownWords {
    fn from(words: &Words) -> Self {
        let texts = words.iter().filter(|(_, text)| !text.is_empty());
        Self(texts.map(|(word, text)| (word, text.to_owned().into())).collect())
    }
}

// In YouTube's own words, or in ours.
pub fn word(word: Word, cx: &App) -> SharedString {
    word_or(word, ours(word), cx)
}

// For a place where the app has another text than elsewhere.
pub fn word_or(word: Word, ours: &'static str, cx: &App) -> SharedString {
    known(word, cx).unwrap_or_else(|| ours.into())
}

// Nothing in English, and for what no answer has said yet.
pub(crate) fn known(word: Word, cx: &App) -> Option<SharedString> {
    cx.try_global::<KnownWords>()?.0.get(&word).cloned()
}

// The same for a text that came with the page itself.
pub fn theirs(text: Option<&str>, ours: impl Into<SharedString>) -> SharedString {
    match text.filter(|text| !text.trim().is_empty()) {
        Some(text) => text.to_owned().into(),
        None => ours.into(),
    }
}

fn ours(word: Word) -> &'static str {
    match word {
        Word::Home => "Home",
        Word::Shorts => "Shorts",
        Word::Subscriptions => "Subscriptions",
        Word::You => "You",
        Word::History => "History",
        Word::Music => "Music",
        Word::Live => "Live",
        Word::Gaming => "Gaming",
        Word::Podcasts => "Podcasts",
        Word::ReportHistory => "Report history",
        Word::ShowMore => "Show more",
        Word::ShowLess => "Show less",
        Word::SignIn => "Sign in",
        Word::SignInOffer => "Sign in to like videos, comment, and subscribe.",
        Word::Settings => "Settings",
        Word::Search => "Search",
        Word::ClearSearch => "Clear search",
        Word::VoiceSearch => "Search with your voice",
        Word::Listening => "Listening...",
        Word::NothingHeard => "Didn't hear that",
        Word::Cancel => "Cancel",
        Word::Close => "Close",
        Word::More => "more",
        Word::Less => "Show less",
        Word::Subscribe => "Subscribe",
        Word::Subscribed => "Subscribed",
        Word::Unsubscribe => "Unsubscribe",
        Word::Like => "Like",
        Word::Unlike => "Unlike",
        Word::Dislike => "Dislike",
        Word::Share => "Share",
        Word::Save => "Save",
        Word::SaveToPlaylist => "Save to playlist",
        Word::MoreActions => "More actions",
        Word::Report => "Report",
        Word::Comments => "Comments",
        Word::Description => "Description",
        Word::Chapters => "Chapters",
        Word::ViewAll => "View all",
        Word::Transcript => "Transcript",
        Word::TranscriptHint => "Follow along using the transcript.",
        Word::ShowTranscript => "Show transcript",
        Word::Likes => "Likes",
        Word::RepeatIsOn => "Repeat chapter is on",
        Word::RepeatIsOff => "Repeat chapter is off",
        Word::AutoplayIsOn => "Autoplay is on",
        Word::AutoplayIsOff => "Autoplay is off",
        Word::UpNext => "Up next",
        Word::MostReplayed => "Most replayed",
        Word::WhyThis => "Why am I seeing this?",
        Word::SignInToSubscribe => "Sign in to subscribe to this channel.",
        Word::SignInToSave => "Sign in to save videos to a playlist.",
        Word::Collaborators => "Collaborators",
        Word::LoopPlaylist => "Loop playlist",
        Word::LoopVideo => "Loop video",
        Word::LoopOff => "Turn off loop",
        Word::ShufflePlaylist => "Shuffle playlist",
        Word::ShuffleIsOn => "Shuffle is on",
        Word::ShuffleIsOff => "Shuffle is off",
        Word::Next => "Next",
        Word::SaveToLibrary => "Save to library",
        Word::RemoveFromLibrary => "Remove from library",
        Word::ReadMore => "Read more",
        Word::ReadLess => "Show less",
        Word::LikeComment => "Like",
        Word::DislikeComment => "Dislike",
        Word::RemoveDislike => "Remove dislike",
        Word::Reply => "Reply",
        Word::AddComment => "Add a comment...",
        Word::SortBy => "Sort by",
        Word::ViewReplies => "View replies",
        Word::MoreReplies => "Show more replies",
        Word::JoinIn => "Want to join the conversation?",
        Word::SignInToGoOn => "Sign in to continue",
        Word::SearchEmoji => "Search emoji",
        Word::NoEmoji => "No emoji found",
        Word::Translating => "Translating...",
        Word::PlayAll => "Play all",
        Word::SavePlaylist => "Save playlist",
        Word::DropPlaylist => "Remove from Library",
        Word::Shuffle => "Shuffle",
        Word::MoreInList => "more",
        Word::SignInToSavePlaylist => "Sign in to save this playlist.",
        Word::Playlists => "Playlists",
        Word::Biography => "Biography",
        Word::Links => "Links",
        Word::MoreInfo => "More info",
        Word::ShareChannel => "Share channel",
        Word::TrailerMore => "READ MORE",
        Word::Filters => "Filters",
        Word::SearchFilters => "Search filters",
        Word::AddToQueue => "Add to queue",
        Word::AddedToQueue => "Added to queue",
        Word::WatchLater => "Watch later",
        Word::Added => "Added",
        Word::FullPlaylist => "View full playlist",
        Word::FullPodcast => "View full podcast",
        Word::AboutShort => "Description",
        Word::Remix => "Remix",
        Word::Captions => "Captions",
        Word::CaptionsOff => "Off",
        Word::Speed => "Playback speed",
        Word::AudioTrack => "Audio track",
        Word::FullScreen => "Full screen",
        Word::Feedback => "Send feedback",
    }
}

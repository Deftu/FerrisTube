use std::collections::HashMap;
use std::path::PathBuf;

pub use ferristube_innertube::Word;
use ferristube_innertube::Words;
use ferristube_text::{Text, choose, youtube};
use gpui::{App, Global, SharedString};

use crate::backend::Backend;
use crate::files::{read_file, write_file};

// What YouTube calls the things that the app has too. Whoever keeps one of them, or a text of ours, observes this.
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
        let known = learnt.borrow_and_update().clone();
        Self::follow(&known, cx);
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
                    Self::follow(&words, cx);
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

    // Our own texts are in the same language, as far as somebody has translated them.
    fn follow(words: &Words, cx: &mut App) {
        choose(words.language());
        cx.set_global(Self::from(words));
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
    word_or(word, ours(word).get(), cx)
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

// For as long as YouTube has said nothing, and always in English.
fn ours(word: Word) -> Text {
    match word {
        Word::Home => youtube::HOME,
        Word::Shorts => youtube::SHORTS,
        Word::Subscriptions => youtube::SUBSCRIPTIONS,
        Word::You => youtube::YOU,
        Word::History => youtube::HISTORY,
        Word::Music => youtube::MUSIC,
        Word::Live => youtube::LIVE,
        Word::Gaming => youtube::GAMING,
        Word::Podcasts => youtube::PODCASTS,
        Word::ReportHistory => youtube::REPORT_HISTORY,
        Word::ShowMore => youtube::SHOW_MORE,
        Word::ShowLess => youtube::SHOW_LESS,
        Word::SignIn => youtube::SIGN_IN,
        Word::SignInOffer => youtube::SIGN_IN_OFFER,
        Word::Settings => youtube::SETTINGS,
        Word::Search => youtube::SEARCH,
        Word::ClearSearch => youtube::CLEAR_SEARCH,
        Word::VoiceSearch => youtube::VOICE_SEARCH,
        Word::Listening => youtube::LISTENING,
        Word::NothingHeard => youtube::NOTHING_HEARD,
        Word::Cancel => youtube::CANCEL,
        Word::Close => youtube::CLOSE,
        Word::More => youtube::MORE,
        Word::Less => youtube::LESS,
        Word::Subscribe => youtube::SUBSCRIBE,
        Word::Subscribed => youtube::SUBSCRIBED,
        Word::Unsubscribe => youtube::UNSUBSCRIBE,
        Word::Like => youtube::LIKE,
        Word::Unlike => youtube::UNLIKE,
        Word::Dislike => youtube::DISLIKE,
        Word::Share => youtube::SHARE,
        Word::Save => youtube::SAVE,
        Word::SaveToPlaylist => youtube::SAVE_TO_PLAYLIST,
        Word::MoreActions => youtube::MORE_ACTIONS,
        Word::Report => youtube::REPORT,
        Word::Comments => youtube::COMMENTS,
        Word::Description => youtube::DESCRIPTION,
        Word::Chapters => youtube::CHAPTERS,
        Word::ViewAll => youtube::VIEW_ALL,
        Word::Transcript => youtube::TRANSCRIPT,
        Word::TranscriptHint => youtube::TRANSCRIPT_HINT,
        Word::ShowTranscript => youtube::SHOW_TRANSCRIPT,
        Word::Likes => youtube::LIKES,
        Word::RepeatIsOn => youtube::REPEAT_IS_ON,
        Word::RepeatIsOff => youtube::REPEAT_IS_OFF,
        Word::AutoplayIsOn => youtube::AUTOPLAY_IS_ON,
        Word::AutoplayIsOff => youtube::AUTOPLAY_IS_OFF,
        Word::UpNext => youtube::UP_NEXT,
        Word::MostReplayed => youtube::MOST_REPLAYED,
        Word::WhyThis => youtube::WHY_THIS,
        Word::SignInToSubscribe => youtube::SIGN_IN_TO_SUBSCRIBE,
        Word::SignInToSave => youtube::SIGN_IN_TO_SAVE,
        Word::Collaborators => youtube::COLLABORATORS,
        Word::LoopPlaylist => youtube::LOOP_PLAYLIST,
        Word::LoopVideo => youtube::LOOP_VIDEO,
        Word::LoopOff => youtube::LOOP_OFF,
        Word::ShufflePlaylist => youtube::SHUFFLE_PLAYLIST,
        Word::ShuffleIsOn => youtube::SHUFFLE_IS_ON,
        Word::ShuffleIsOff => youtube::SHUFFLE_IS_OFF,
        Word::Next => youtube::NEXT,
        Word::SaveToLibrary => youtube::SAVE_TO_LIBRARY,
        Word::RemoveFromLibrary => youtube::REMOVE_FROM_LIBRARY,
        Word::ReadMore => youtube::READ_MORE,
        Word::ReadLess => youtube::READ_LESS,
        Word::LikeComment => youtube::LIKE_COMMENT,
        Word::DislikeComment => youtube::DISLIKE_COMMENT,
        Word::RemoveDislike => youtube::REMOVE_DISLIKE,
        Word::Reply => youtube::REPLY,
        Word::AddComment => youtube::ADD_COMMENT,
        Word::SortBy => youtube::SORT_BY,
        Word::ViewReplies => youtube::VIEW_REPLIES,
        Word::MoreReplies => youtube::MORE_REPLIES,
        Word::JoinIn => youtube::JOIN_IN,
        Word::SignInToGoOn => youtube::SIGN_IN_TO_GO_ON,
        Word::SearchEmoji => youtube::SEARCH_EMOJI,
        Word::NoEmoji => youtube::NO_EMOJI,
        Word::Translating => youtube::TRANSLATING,
        Word::PlayAll => youtube::PLAY_ALL,
        Word::SavePlaylist => youtube::SAVE_PLAYLIST,
        Word::DropPlaylist => youtube::DROP_PLAYLIST,
        Word::Shuffle => youtube::SHUFFLE,
        Word::MoreInList => youtube::MORE_IN_LIST,
        Word::SignInToSavePlaylist => youtube::SIGN_IN_TO_SAVE_PLAYLIST,
        Word::Playlists => youtube::PLAYLISTS,
        Word::Biography => youtube::BIOGRAPHY,
        Word::Links => youtube::LINKS,
        Word::MoreInfo => youtube::MORE_INFO,
        Word::ShareChannel => youtube::SHARE_CHANNEL,
        Word::TrailerMore => youtube::TRAILER_MORE,
        Word::Filters => youtube::FILTERS,
        Word::SearchFilters => youtube::SEARCH_FILTERS,
        Word::AddToQueue => youtube::ADD_TO_QUEUE,
        Word::AddedToQueue => youtube::ADDED_TO_QUEUE,
        Word::WatchLater => youtube::WATCH_LATER,
        Word::Added => youtube::ADDED,
        Word::FullPlaylist => youtube::FULL_PLAYLIST,
        Word::FullPodcast => youtube::FULL_PODCAST,
        Word::AboutShort => youtube::ABOUT_SHORT,
        Word::Remix => youtube::REMIX,
        Word::Captions => youtube::CAPTIONS,
        Word::CaptionsOff => youtube::CAPTIONS_OFF,
        Word::Speed => youtube::SPEED,
        Word::AudioTrack => youtube::AUDIO_TRACK,
        Word::FullScreen => youtube::FULL_SCREEN,
        Word::Feedback => youtube::FEEDBACK,
    }
}

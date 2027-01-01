use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use tokio::sync::watch::Receiver;

mod comments;
mod lists;
mod short;
mod video_page;

use crate::api::YouTube;
use crate::json::{array, find, find_all, text};

// What both YouTube and the apps have on nearly every page.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum Word {
    Home,
    Shorts,
    Subscriptions,
    You,
    History,
    Music,
    Live,
    Gaming,
    Podcasts,
    ReportHistory,
    ShowMore,
    ShowLess,
    SignIn,
    // What an account is good for.
    SignInOffer,
    Settings,
    Search,
    ClearSearch,
    VoiceSearch,
    Listening,
    NothingHeard,
    Cancel,
    Close,
    // Opens a description. Without the dots around it.
    More,
    // Closes it. Some languages have another word for it than for a list.
    Less,
    Subscribe,
    Subscribed,
    Unsubscribe,
    Like,
    Unlike,
    Dislike,
    Share,
    Save,
    SaveToPlaylist,
    MoreActions,
    Report,
    Comments,
    Description,
    Chapters,
    ViewAll,
    Transcript,
    TranscriptHint,
    ShowTranscript,
    Likes,
    RepeatIsOn,
    RepeatIsOff,
    AutoplayIsOn,
    AutoplayIsOff,
    UpNext,
    MostReplayed,
    // Below a note about a topic.
    WhyThis,
    SignInToSubscribe,
    SignInToSave,
    Collaborators,
    LoopPlaylist,
    LoopVideo,
    LoopOff,
    ShufflePlaylist,
    ShuffleIsOn,
    ShuffleIsOff,
    Next,
    SaveToLibrary,
    RemoveFromLibrary,
    // The next ones are about comments and posts. YouTube has its own word for a video and for a comment that are liked.
    ReadMore,
    ReadLess,
    LikeComment,
    DislikeComment,
    RemoveDislike,
    Reply,
    AddComment,
    SortBy,
    ViewReplies,
    MoreReplies,
    JoinIn,
    SignInToGoOn,
    SearchEmoji,
    NoEmoji,
    Translating,
    // The next ones are about playlists, channels, searches and cards.
    PlayAll,
    SavePlaylist,
    DropPlaylist,
    Shuffle,
    // Opens what a playlist or a channel says about itself, without the dots around it.
    MoreInList,
    SignInToSavePlaylist,
    Playlists,
    Biography,
    Links,
    MoreInfo,
    ShareChannel,
    TrailerMore,
    Filters,
    SearchFilters,
    AddToQueue,
    AddedToQueue,
    // The list, and the button that puts a video into it.
    WatchLater,
    Added,
    FullPlaylist,
    FullPodcast,
    // The next ones come with a Short. The player shows some of them too.
    AboutShort,
    Remix,
    Captions,
    CaptionsOff,
    Speed,
    AudioTrack,
    FullScreen,
    Feedback,
}

// How YouTube writes them in the language of the requests, as far as its answers have said. None in English.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Words {
    language: String,
    texts: BTreeMap<Word, String>,
}

impl YouTube {
    // They change with the answers.
    pub fn words(&self) -> Receiver<Words> {
        self.words.subscribe()
    }

    // From an earlier start. Nothing happens if they are in another language.
    pub fn recall_words(&self, words: Words) {
        if self.locale().language.as_ref().is_some_and(|language| *language != words.language) {
            return;
        }
        self.words.send_if_modified(|known| {
            let is_first = known.language.is_empty();
            if is_first {
                *known = words;
            }
            is_first
        });
    }
}

impl Words {
    pub fn iter(&self) -> impl Iterator<Item = (Word, &str)> {
        self.texts.iter().map(|(word, text)| (*word, text.as_str()))
    }

    // The guide has words that no page has.
    pub fn lacks_guide(&self) -> bool {
        !is_english(&self.language) && !self.texts.contains_key(&Word::Home)
    }

    pub fn language(&self) -> &str {
        &self.language
    }

    // Whether the answer had anything new.
    pub(crate) fn learn(&mut self, language: &str, response: &Value) -> bool {
        let mut is_new = self.language != language;
        if is_new {
            *self = Self { language: language.to_owned(), texts: BTreeMap::new() };
        }
        if is_english(language) {
            return is_new;
        }
        for (word, text) in top_bar(response)
            .into_iter()
            .chain(guide(response))
            .chain(video_page::words(response))
            .chain(comments::words(response))
            .chain(lists::words(response))
            .chain(short::words(response))
        {
            let text = text.trim();
            if !text.is_empty() && self.texts.get(&word).is_none_or(|known| known != text) {
                self.texts.insert(word, text.to_owned());
                is_new = true;
            }
        }
        let lacks = |word| !self.texts.contains_key(&word);
        let spare = lists::spare_words(response, lacks).into_iter().chain(short::spare_words(response));
        for (word, text) in spare.collect::<Vec<_>>() {
            let text = text.trim();
            if !text.is_empty() && !self.texts.contains_key(&word) {
                self.texts.insert(word, text.to_owned());
                is_new = true;
            }
        }
        is_new
    }
}

// Not known yet, or one that the apps are written in.
pub(crate) fn is_english(language: &str) -> bool {
    matches!(language.split('-').next(), Some("" | "en"))
}

fn top_bar(response: &Value) -> Vec<(Word, String)> {
    let bar = &response["topbar"]["desktopTopbarRenderer"];
    if bar.is_null() {
        return Vec::new();
    }
    let label = |button: &Value| text(&button["buttonRenderer"]["accessibilityData"]["accessibilityData"]["label"]);
    let search = &bar["searchbox"]["fusionSearchboxRenderer"];
    let voice = find(&bar["voiceSearchButton"], "voiceSearchDialogRenderer").unwrap_or(&Value::Null);
    let shortcuts = &bar["hotkeyDialog"]["hotkeyDialogRenderer"];
    let mut words = vec![
        (Word::Search, text(&search["placeholderText"])),
        (Word::ClearSearch, label(&search["clearButton"])),
        (Word::VoiceSearch, label(&bar["voiceSearchButton"])),
        (Word::Listening, text(&voice["placeholderHeader"])),
        (Word::NothingHeard, text(&voice["promptHeader"])),
        (Word::Cancel, text(&voice["microphoneButtonAriaLabel"])),
        (Word::Close, text(&shortcuts["dismissButton"]["buttonRenderer"]["text"])),
    ];
    // Only for someone who isn't signed in.
    for button in array(&bar["topbarButtons"]) {
        let (sign_in, settings) = (&button["buttonRenderer"], &button["topbarMenuButtonRenderer"]);
        if sign_in["icon"]["iconType"] == "AVATAR_LOGGED_OUT" {
            words.push((Word::SignIn, text(&sign_in["text"])));
        }
        if settings["icon"]["iconType"] == "MORE_VERT" {
            words.push((Word::Settings, text(&settings["tooltip"])));
        }
    }
    words.into_iter().filter_map(|(word, text)| Some((word, text?))).collect()
}

fn guide(response: &Value) -> Vec<(Word, String)> {
    let mut words = Vec::new();
    for item in array(&response["items"]) {
        let offer = &item["guideSigninPromoRenderer"];
        words.push((Word::SignInOffer, text(&offer["descriptiveText"])));
        words.push((Word::SignIn, text(&offer["signInButton"]["buttonRenderer"]["text"])));
        let entries = &item["guideSectionRenderer"]["items"];
        for entry in array(entries) {
            let fold = &entry["guideCollapsibleEntryRenderer"];
            let name = |item: &str| text(&fold[item]["guideEntryRenderer"]["formattedTitle"]);
            words.extend([(Word::ShowMore, name("expanderItem")), (Word::ShowLess, name("collapserItem"))]);
        }
        let mut found = Vec::new();
        find_all(entries, "guideEntryRenderer", &mut found);
        words.extend(found.into_iter().filter_map(|entry| Some((place(entry)?, text(&entry["formattedTitle"])))));
    }
    words.into_iter().filter_map(|(word, text)| Some((word, text?))).collect()
}

fn place(entry: &Value) -> Option<Word> {
    if entry["serviceEndpoint"]["reelWatchEndpoint"].is_object() {
        return Some(Word::Shorts);
    }
    Some(match entry["navigationEndpoint"]["browseEndpoint"]["browseId"].as_str()? {
        "FEwhat_to_watch" => Word::Home,
        "FEsubscriptions" => Word::Subscriptions,
        "FElibrary" => Word::You,
        "FEhistory" => Word::History,
        "UC-9-kyTW8ZkZNDHQJ6FgpwQ" => Word::Music,
        "UC4R8DWoMoI7CAwX8_LjQHig" => Word::Live,
        "UCOpNcN46UbXVtpKMrmU4Abg" => Word::Gaming,
        "FEpodcasts_destination" => Word::Podcasts,
        "SPreport_history" => Word::ReportHistory,
        _ => return None,
    })
}

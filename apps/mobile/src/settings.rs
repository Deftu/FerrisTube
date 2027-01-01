use std::fs;
use std::io::ErrorKind;
use std::path::PathBuf;
use std::sync::Arc;

use ferristube_backend::downloads::SavedDownloads;
use ferristube_backend::saved_playback::SavedPlayback;
use ferristube_backend::tools::{Choices, SavedExtensions};
use ferristube_backend::{Backend, replace_file};
use ferristube_innertube::AudioTaste;
use ferristube_ui::captions::{CaptionStore, SavedCaptions};
use ferristube_ui::theme::{Appearance, Theme};
use gpui::{App, Global, WindowAppearance};
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use tokio::task::spawn_blocking;

use crate::Phone;
use crate::user_extensions::SavedUserExtensions;

const FILE: &str = "settings.json";
const DISLIKES: &str = "return-dislike";

// What the person has chosen. The names are the same as on a computer.
#[derive(Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub autoplay: bool,
    pub stable_volume: bool,
    // The voices louder, where YouTube has made that.
    pub voice_boost: bool,
    // Whether videos start where they were left.
    pub resumes: bool,
    pub playback: SavedPlayback,
    pub extensions: SavedExtensions,
    pub user_extensions: SavedUserExtensions,
    pub on_phone: OnPhone,
    // What early versions called the switch of the extension for dislikes.
    #[serde(skip_serializing)]
    shows_dislikes: Option<bool>,
    pub captions: SavedCaptions,
    pub appearance: Appearance,
    // What YouTube's texts are in, and how YouTube's list writes it. Nothing means the phone's own.
    pub language: Option<String>,
    pub language_name: Option<String>,
    pub downloads: SavedDownloads,
    // Mobile data costs money.
    pub downloads_wifi_only: bool,
    // The newest video of the subscriptions when the person looked last.
    pub seen: Option<Seen>,
    // Whether the person has said yes to unlisted videos on a TV.
    pub unlisted_on_tv: bool,
    pub looks_for_updates: bool,
    // In seconds since 1970. Until then, the log has more in it.
    pub detailed_log_until: Option<u64>,
    // The version that the person was about to load when they went to the phone's settings to allow it.
    pub awaited_update: Option<String>,
    // The newest text that has to be on the disk. Nothing if the file can't be read, so that it isn't lost.
    #[serde(skip)]
    wanted: Option<Arc<Mutex<Vec<u8>>>>,
}

// Whether something may begin to play that nobody has picked.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum ByItself {
    #[default]
    Always,
    OnWifi,
    Never,
}

// Whether the sound goes on while nobody sees the app.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(from = "SavedBackground")]
pub enum Background {
    #[default]
    Off,
    WithHeadphones,
    Always,
}

// It was a switch at first.
#[derive(Deserialize)]
#[serde(untagged)]
enum SavedBackground {
    Switch(bool),
    Name(String),
}

impl From<SavedBackground> for Background {
    fn from(saved: SavedBackground) -> Self {
        match saved {
            SavedBackground::Switch(true) => Self::Always,
            SavedBackground::Name(name) if name == "Always" => Self::Always,
            SavedBackground::Name(name) if name == "WithHeadphones" => Self::WithHeadphones,
            SavedBackground::Switch(false) | SavedBackground::Name(_) => Self::Off,
        }
    }
}

// What a computer has no use for.
#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct OnPhone {
    // The number in a quality's label, while each byte may cost something. Nothing means Auto.
    pub mobile_quality: Option<u32>,
    pub plays_in_background: Background,
    // Whether a video that was just paused goes on once headphones connect.
    pub goes_on_with_headphones: bool,
    // Whether a volume of zero pauses what plays.
    pub pauses_when_silent: bool,
    // Whether the video goes on above other apps.
    pub has_small_window: bool,
    // Whether the videos and links that a channel puts over its video show there.
    pub has_channel_cards: bool,
    // Of a channel, on its page.
    pub trailers: ByItself,
    // Whether a stream in full screen has its chat beside it.
    pub has_chat_beside: bool,
    // Whether the player has a button for the video's link, and one for the link to the second that shows.
    pub has_copy_link: bool,
    pub has_copy_link_at_time: bool,
    // Whether turning the phone turns the view in a video that goes all around the person.
    pub looks_by_turning: bool,
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct Seen {
    // As `owner_key` names them.
    pub owner: String,
    pub video: String,
}

impl Default for OnPhone {
    fn default() -> Self {
        Self {
            mobile_quality: None,
            plays_in_background: Background::default(),
            goes_on_with_headphones: false,
            pauses_when_silent: false,
            has_small_window: false,
            has_channel_cards: true,
            trailers: ByItself::default(),
            has_chat_beside: false,
            has_copy_link: true,
            has_copy_link_at_time: true,
            looks_by_turning: false,
        }
    }
}

impl Global for Settings {}

impl Default for Settings {
    fn default() -> Self {
        Self {
            autoplay: true,
            stable_volume: true,
            voice_boost: false,
            resumes: true,
            playback: SavedPlayback::default(),
            extensions: SavedExtensions::new(),
            user_extensions: SavedUserExtensions::default(),
            on_phone: OnPhone::default(),
            shows_dislikes: None,
            captions: SavedCaptions::default(),
            appearance: Appearance::default(),
            language: None,
            language_name: None,
            downloads: SavedDownloads::default(),
            downloads_wifi_only: true,
            seen: None,
            unlisted_on_tv: false,
            looks_for_updates: true,
            detailed_log_until: None,
            awaited_update: None,
            wanted: None,
        }
    }
}

impl Settings {
    pub fn file(cx: &App) -> PathBuf {
        cx.global::<Phone>().folders.files.join(FILE)
    }

    pub fn load(cx: &App) -> Self {
        let wanted = Some(Arc::default());
        match fs::read(Self::file(cx)) {
            Ok(text) => match serde_json::from_slice::<Self>(&text) {
                Ok(settings) => return Self { wanted, ..settings }.adopt(),
                Err(error) => log::error!("the settings can't be read: {error}"),
            },
            Err(error) if error.kind() == ErrorKind::NotFound => return Self { wanted, ..Self::default() },
            Err(error) => log::error!("the settings can't be read: {error}"),
        }
        Self::default()
    }

    fn adopt(mut self) -> Self {
        self.playback.limit();
        if let Some(is_on) = self.shows_dislikes.take() {
            let kept = Choices { is_on: Some(is_on), ..Choices::default() };
            self.extensions.entry(DISLIKES.into()).or_insert(kept);
        }
        self
    }

    pub fn change(change: impl FnOnce(&mut Self), cx: &mut App) {
        change(cx.global_mut::<Self>());
        CaptionStore::save(cx.global::<Self>(), cx);
    }

    // Colours the app, and the clock and buttons that the system draws around it. `device` is how the phone looks.
    pub fn show_appearance(device: WindowAppearance, cx: &mut App) {
        let chosen = cx.global::<Self>().appearance;
        cx.set_global(Theme::chosen(chosen, device, cx));
        cx.refresh_windows();
    }

    // Until the next call, the system goes by this too.
    pub fn tell_appearance(cx: &App) {
        cx.set_window_appearance(match cx.global::<Self>().appearance {
            Appearance::Device => None,
            Appearance::Dark | Appearance::Black => Some(WindowAppearance::Dark),
            Appearance::Light => Some(WindowAppearance::Light),
        });
    }

    pub fn taste(&self) -> AudioTaste {
        AudioTaste { stable_volume: self.stable_volume, voice_boost: self.voice_boost }
    }
}

impl CaptionStore for Settings {
    fn captions(&self) -> &SavedCaptions {
        &self.captions
    }

    fn captions_mut(&mut self) -> &mut SavedCaptions {
        &mut self.captions
    }

    fn save(&self, cx: &App) {
        let Some(wanted) = self.wanted.clone() else { return };
        match serde_json::to_vec_pretty(self) {
            Ok(text) => *wanted.lock() = text,
            Err(error) => return log::error!("the settings can't be written: {error}"),
        }
        let path = Self::file(cx);
        cx.global::<Backend>().finish(async move {
            // Held while writing, so the newest text is also the last one there.
            spawn_blocking(move || replace_file(&path, &wanted.lock())).await?
        });
    }
}

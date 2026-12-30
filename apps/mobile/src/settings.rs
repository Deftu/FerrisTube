use std::fs;
use std::io::ErrorKind;
use std::path::PathBuf;
use std::sync::Arc;

use ferristube_backend::{Backend, replace_file};
use ferristube_innertube::AudioTaste;
use ferristube_ui::captions::{CaptionStore, SavedCaptions};
use ferristube_ui::theme::{Appearance, Theme};
use gpui::{App, Global, WindowAppearance};
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use tokio::task::spawn_blocking;

use crate::Phone;

const FILE: &str = "settings.json";

// What the person has chosen. The names are the same as on a computer.
#[derive(Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub autoplay: bool,
    pub stable_volume: bool,
    pub shows_dislikes: bool,
    pub captions: SavedCaptions,
    pub appearance: Appearance,
    // The newest video of the subscriptions when the person looked last.
    pub seen: Option<Seen>,
    // The newest text that has to be on the disk. Nothing if the file can't be read, so that it isn't lost.
    #[serde(skip)]
    wanted: Option<Arc<Mutex<Vec<u8>>>>,
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct Seen {
    // As `owner_key` names them.
    pub owner: String,
    pub video: String,
}

impl Global for Settings {}

impl Default for Settings {
    fn default() -> Self {
        Self {
            autoplay: true,
            stable_volume: true,
            shows_dislikes: true,
            captions: SavedCaptions::default(),
            appearance: Appearance::default(),
            seen: None,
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
                Ok(settings) => return Self { wanted, ..settings },
                Err(error) => log::error!("the settings can't be read: {error}"),
            },
            Err(error) if error.kind() == ErrorKind::NotFound => return Self { wanted, ..Self::default() },
            Err(error) => log::error!("the settings can't be read: {error}"),
        }
        Self::default()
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
        AudioTaste { stable_volume: self.stable_volume, voice_boost: false }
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

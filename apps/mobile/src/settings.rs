use std::fs;
use std::io::ErrorKind;
use std::path::PathBuf;
use std::sync::Arc;

use ferristube_backend::{Backend, replace_file};
use ferristube_innertube::AudioTaste;
use ferristube_ui::captions::{CaptionStore, SavedCaptions};
use gpui::{App, Global};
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
    // The newest text that has to be on the disk. Nothing if the file can't be read, so that it isn't lost.
    #[serde(skip)]
    wanted: Option<Arc<Mutex<Vec<u8>>>>,
}

impl Global for Settings {}

impl Default for Settings {
    fn default() -> Self {
        Self {
            autoplay: true,
            stable_volume: true,
            shows_dislikes: true,
            captions: SavedCaptions::default(),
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

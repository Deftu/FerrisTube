use std::env::current_exe;
use std::fs::{self, File};
use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::thread::sleep;
use std::time::Duration;

use anyhow::{Context, Result, ensure};
use directories::ProjectDirs;
use ferristube_backend::downloads::SavedDownloads;
use ferristube_innertube::AudioTaste;
use gpui::{App, Global};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use tokio::sync::Mutex;
use tokio::task::spawn_blocking;

use crate::app_icon::AppIcon;
use crate::backend::Backend;
use crate::browser::SavedLinks;
use crate::extensions::SavedExtensions;
use crate::feel::SavedFeel;
use crate::former_extension::adopt_saved;
use crate::keymap::{Keymap, SavedShortcuts};
use crate::page_direction::PageDirection;
use crate::player::SavedCaptions;
use crate::saved_playback::SavedPlayback;
use crate::start_page::StartPage;
use crate::theme::Appearance;
use crate::user_extensions::SavedUserExtensions;

// Set when the file is there but can't be read. It isn't written then, or everything in it would be lost.
static IS_UNREADABLE: AtomicBool = AtomicBool::new(false);
static NEXT: AtomicU64 = AtomicU64::new(1);
// The newest save on disk. Held while writing, because saves can start out of order.
static WRITTEN: Mutex<u64> = Mutex::const_new(0);

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub volume: f32,
    pub is_muted: bool,
    pub stable_volume: bool,
    // The voices louder, where YouTube has made that.
    pub voice_boost: bool,
    pub theater: bool,
    pub guide_open: bool,
    pub subscriptions_as_list: bool,
    pub autoplay: bool,
    // Whether videos start where they were left.
    pub resumes: bool,
    // Whether the media keys work here, and the system shows what plays.
    pub media_controls: bool,
    pub plays_on_hover: bool,
    pub playback: SavedPlayback,
    pub hdr: bool,
    // Also where the display can't show it.
    pub hdr_everywhere: bool,
    pub captions: SavedCaptions,
    // The ones picked last come first.
    pub recent_emojis: Vec<String>,
    pub mini_width: f32,
    pub animates_full_screen: bool,
    // In milliseconds.
    pub full_screen_speed: f32,
    // Of the tall window, once it was resized by hand.
    pub shorts_window: Option<[f32; 2]>,
    pub app_icon: AppIcon,
    pub appearance: Appearance,
    pub feel: SavedFeel,
    // YouTube's codes. Without one, YouTube decides.
    pub language: Option<String>,
    // What YouTube decided on last time, so that the page knows its direction from the start.
    pub found_language: Option<String>,
    pub page_direction: PageDirection,
    pub location: Option<String>,
    // What voice search listens for. Without one, it's YouTube's language.
    pub voice_language: Option<String>,
    pub restricted_mode: bool,
    pub start_page: StartPage,
    // Whether a link leaves out what tells YouTube who shared it.
    pub clean_links: bool,
    pub exact_dates: bool,
    pub looks_for_updates: bool,
    pub shortcuts: SavedShortcuts,
    pub desktop_notifications: bool,
    // Beside the clock, after the window is closed.
    pub keeps_running: bool,
    pub continues_in_pip: bool,
    pub links: SavedLinks,
    // Whether it's on by hand. It only counts while its extension is on.
    pub streamer_mode: bool,
    pub downloads: SavedDownloads,
    // What the paired devices call this one. Without one, it's the computer's name.
    pub device_name: Option<String>,
    // Whether the person has said yes to unlisted videos on a TV.
    pub unlisted_on_tv: bool,
    pub extensions: SavedExtensions,
    pub user_extensions: SavedUserExtensions,
}

impl Global for Settings {}

impl Default for Settings {
    fn default() -> Self {
        Self {
            volume: 1.0,
            is_muted: false,
            stable_volume: true,
            voice_boost: false,
            theater: false,
            guide_open: true,
            subscriptions_as_list: false,
            autoplay: true,
            resumes: true,
            media_controls: true,
            plays_on_hover: true,
            playback: SavedPlayback::default(),
            hdr: true,
            hdr_everywhere: false,
            captions: SavedCaptions::default(),
            recent_emojis: Vec::new(),
            mini_width: 400.0,
            animates_full_screen: true,
            full_screen_speed: 250.0,
            shorts_window: None,
            app_icon: AppIcon::default(),
            appearance: Appearance::default(),
            feel: SavedFeel::default(),
            language: None,
            found_language: None,
            page_direction: PageDirection::default(),
            location: None,
            voice_language: None,
            restricted_mode: false,
            start_page: StartPage::default(),
            clean_links: false,
            exact_dates: false,
            looks_for_updates: true,
            shortcuts: SavedShortcuts::default(),
            desktop_notifications: false,
            keeps_running: false,
            continues_in_pip: false,
            links: SavedLinks::default(),
            streamer_mode: true,
            downloads: SavedDownloads::default(),
            device_name: None,
            unlisted_on_tv: false,
            extensions: SavedExtensions::new(),
            user_extensions: SavedUserExtensions::default(),
        }
    }
}

// Beside the program, it keeps everything but the sign-in in this folder.
const READ_TRIES: usize = 5;
const READ_AGAIN: Duration = Duration::from_millis(100);
const PORTABLE: &str = "portable.txt";

pub struct Folders {
    pub settings: PathBuf,
    pub cache: PathBuf,
    pub sign_in: PathBuf,
    pub voice: PathBuf,
    // Unless the person has chosen another one.
    pub downloads: PathBuf,
}

impl Folders {
    pub fn find() -> Result<Self> {
        let program = current_exe()?;
        if program.with_file_name(PORTABLE).is_file() {
            let data = program.with_file_name("data");
            return Ok(Self {
                settings: data.join("settings.json"),
                cache: data.join("cache"),
                sign_in: data.join("sign-in"),
                voice: data.join("voice"),
                downloads: data.join("downloads"),
            });
        }
        let project = ProjectDirs::from("dev", "Deftu", "Ferristube").context("no home folder found")?;
        Ok(Self {
            settings: project.config_dir().join("settings.json"),
            cache: project.cache_dir().to_owned(),
            sign_in: project.data_local_dir().join("sign-in"),
            voice: project.data_local_dir().join("voice"),
            downloads: project.data_local_dir().join("downloads"),
        })
    }
}

impl Global for Folders {}

// Nothing if there is no file yet.
fn read(path: &Path) -> Option<String> {
    for _ in 0..READ_TRIES {
        match fs::read(path) {
            Ok(bytes) => return Some(String::from_utf8_lossy(&bytes).into_owned()),
            Err(error) if error.kind() == ErrorKind::NotFound => return None,
            // Another program can have it open for a moment.
            Err(error) => log::warn!("the settings can't be read: {error}"),
        }
        sleep(READ_AGAIN);
    }
    IS_UNREADABLE.store(true, Ordering::Relaxed);
    None
}

// Leaves out the smallest parts of an object that `is_sound` refuses. Nothing if nothing is left to keep.
fn sound_part(value: Value, is_sound: &dyn Fn(Value) -> bool) -> Option<Value> {
    if is_sound(value.clone()) {
        return Some(value);
    }
    let Value::Object(fields) = value else { return None };
    let kept: Map<_, _> = fields
        .into_iter()
        .filter_map(|(name, field)| {
            let field = sound_part(field, &|field| is_sound(json!({ name.as_str(): field })))?;
            Some((name, field))
        })
        .collect();
    let kept = Value::Object(kept);
    is_sound(kept.clone()).then_some(kept)
}

impl Settings {
    pub fn taste(&self) -> AudioTaste {
        AudioTaste { stable_volume: self.stable_volume, voice_boost: self.voice_boost }
    }

    pub fn load(folders: &Folders) -> Self {
        let Some(text) = read(&folders.settings) else { return Self::default() };
        let mut settings: Self = serde_json::from_str(&text).unwrap_or_else(|error| {
            log::warn!("parts of the settings file are damaged: {error}");
            let copy = folders.settings.with_file_name("settings-damaged.json");
            if let Err(error) = fs::copy(&folders.settings, copy) {
                log::error!("the damaged settings weren't copied: {error}");
            }
            Self::salvage(&text)
        });
        settings.playback.limit();
        adopt_saved(&mut settings);
        Keymap::follow(&settings.shortcuts);
        settings
    }

    // Everything that can still be understood.
    fn salvage(text: &str) -> Self {
        let read = |value: Value| serde_json::from_value::<Self>(value);
        let whole = serde_json::from_str(text).ok();
        let sound = whole.and_then(|whole| sound_part(whole, &|value| read(value).is_ok()));
        sound.and_then(|sound| read(sound).ok()).unwrap_or_default()
    }

    pub fn full_screen_time(&self) -> Duration {
        Duration::from_millis(self.full_screen_speed.clamp(100.0, 800.0) as u64)
    }

    pub fn save(&self, cx: &App) {
        Keymap::follow(&self.shortcuts);
        let (settings, path) = (self.clone(), cx.global::<Folders>().settings.clone());
        let number = NEXT.fetch_add(1, Ordering::Relaxed);
        cx.global::<Backend>().finish(async move { spawn_blocking(move || settings.write(&path, number)).await? });
    }

    fn write(&self, path: &Path, number: u64) -> Result<()> {
        ensure!(!IS_UNREADABLE.load(Ordering::Relaxed), "the settings couldn't be read, so they aren't replaced");
        let mut written = WRITTEN.blocking_lock();
        if *written > number {
            return Ok(());
        }
        if let Some(folder) = path.parent() {
            fs::create_dir_all(folder)?;
        }
        let partial = path.with_extension("partial");
        let mut file = File::create(&partial)?;
        file.write_all(&serde_json::to_vec_pretty(self)?)?;
        // Otherwise a power cut can leave an empty file under the right name.
        file.sync_all()?;
        drop(file);
        fs::rename(partial, path).context("saving the settings")?;
        *written = number;
        Ok(())
    }
}

use std::fs::{File, read_dir};
use std::io::Read;
use std::path::{Path, PathBuf};

use serde_json::{Value, from_slice};

use crate::names::{Group, SETTINGS, group};
use crate::places::Places;

const LARGEST: u64 = 8 << 20;
const CHOSEN_FOLDER: &str = "/downloads/folder";
const FORMER_FOLDERS: &str = "/downloads/former_folders";
const SCREENSHOTS: &str = "/playback/screenshots/folder";

// Folders that the person has chosen, from the settings and from every copy of them.
#[derive(Default)]
pub struct Saved {
    pub videos: Vec<PathBuf>,
    pub screenshots: Vec<PathBuf>,
}

impl Saved {
    pub fn read(places: &Places) -> Self {
        let mut saved = Self::default();
        for entry in read_dir(places.config.path()).into_iter().flatten().flatten() {
            let name = entry.file_name();
            let Some(name) = name.to_str() else { continue };
            let is_settings = name.starts_with(SETTINGS.trim_end_matches(".json"));
            if is_settings && group(name) == Some(Group::Settings) {
                saved.add(&entry.path());
            }
        }
        saved
    }

    fn add(&mut self, file: &Path) {
        let mut text = Vec::new();
        let read = File::open(file).and_then(|file| file.take(LARGEST).read_to_end(&mut text));
        if let Err(error) = read {
            log::warn!("looking for chosen folders in the settings: {error}");
            return;
        }
        // A damaged copy is kept as it was, so this can fail.
        let Ok(settings) = from_slice::<Value>(&text) else { return };
        let former = settings.pointer(FORMER_FOLDERS).and_then(Value::as_array).into_iter().flatten();
        for folder in settings.pointer(CHOSEN_FOLDER).into_iter().chain(former) {
            add(folder, &mut self.videos);
        }
        settings.pointer(SCREENSHOTS).into_iter().for_each(|folder| add(folder, &mut self.screenshots));
    }
}

fn add(folder: &Value, folders: &mut Vec<PathBuf>) {
    let folder = folder.as_str().map(PathBuf::from).filter(|folder| folder.is_absolute());
    if let Some(folder) = folder.filter(|folder| !folders.contains(folder)) {
        folders.push(folder);
    }
}

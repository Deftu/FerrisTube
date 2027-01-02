use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;

use ferristube_innertube::{SphereFormat, Storyboard};
use ferristube_player::{Files, SphereFormat as FileSphere};
use jiff::Timestamp;
use sanitize_filename::{Options, sanitize_with_options};

use crate::export::ExportKind;
use crate::info::SharedInfo;
use crate::manifest::{AudioInfo, CaptionFile, CaptionInfo, Manifest, Stage};
use crate::picture::Picture;
use crate::problem::{Problem, ProblemKind};
use crate::site::Container;
use crate::store::Folder;
use crate::video_id::VideoId;
use crate::why::Why;

// Windows allows 255 characters for a name and, for many programs, 260 for the whole path.
const LONGEST_NAME: usize = 120;

// A finished download.
#[derive(Clone, Debug)]
pub struct Saved {
    pub id: VideoId,
    pub title: String,
    pub channel: String,
    pub channel_id: String,
    pub info: SharedInfo,
    pub duration: f64,
    // As `AudioFormat::loudness_db`.
    pub loudness_db: Option<f64>,
    pub audio_track: Option<AudioInfo>,
    pub quality: Option<String>,
    pub captions: Vec<CaptionInfo>,
    pub thumbnail: Option<PathBuf>,
    // Nothing if only the sound was wanted.
    pub video: Option<PathBuf>,
    pub(crate) sphere: Option<SphereFormat>,
    pub audio: PathBuf,
    pub size: u64,
    pub downloaded: Timestamp,
    // Extras that didn't load, in words for the person.
    pub missing: Vec<String>,
    pub(crate) video_container: Option<Container>,
    pub(crate) audio_container: Container,
    pub(crate) caption_files: Vec<CaptionFile>,
    pub(crate) pictures: HashMap<String, PathBuf>,
    pub(crate) folder: Folder,
}

impl Saved {
    pub(crate) fn read(manifest: &Manifest, folder: Folder) -> Result<Self, Problem> {
        let (Stage::Finished(downloaded), Some(audio)) = (&manifest.stage, &manifest.audio) else {
            return Err(Problem::because(ProblemKind::NotFinished, Why::NotFinished));
        };
        let path = |name: &str| folder.file(name);
        let pictures = folder.files(manifest.info.pictures().filter_map(|picture| picture.file.as_deref()))?;
        let video = manifest.video.as_ref();
        Ok(Self {
            id: manifest.id,
            title: manifest.title.clone(),
            channel: manifest.channel.clone(),
            channel_id: manifest.channel_id.clone(),
            info: manifest.info.clone(),
            duration: manifest.duration,
            loudness_db: manifest.loudness_db,
            audio_track: manifest.audio_track.clone(),
            quality: video.and_then(|video| video.label.clone()),
            captions: manifest.captions.iter().map(|caption| caption.info.clone()).collect(),
            thumbnail: manifest.thumbnail.as_deref().map(path).transpose()?,
            video: video.map(|video| path(&video.name)).transpose()?,
            sphere: video.and_then(|video| video.sphere),
            audio: path(&audio.name)?,
            size: manifest.saved(),
            downloaded: *downloaded,
            missing: manifest.missing.clone(),
            video_container: video.map(|video| video.container),
            audio_container: audio.container,
            caption_files: manifest.captions.clone(),
            pictures,
            folder,
        })
    }

    // Nothing if it didn't load.
    pub fn picture(&self, picture: &Picture) -> Option<&PathBuf> {
        self.pictures.get(picture.file.as_ref()?)
    }

    // Its sheets are files. A sheet that didn't load has no address.
    pub fn storyboard(&self) -> Option<Storyboard> {
        let previews = self.info.previews.as_ref()?;
        let path = |sheet| Some(Arc::from(self.picture(sheet)?.to_str()?));
        let sheets: Vec<Option<Arc<str>>> = previews.sheets.iter().map(path).collect();
        if sheets.iter().all(Option::is_none) {
            return None;
        }
        Storyboard::saved(previews.level(sheets.into_iter().map(Option::unwrap_or_default).collect()))
    }

    // For `Playback::open_files`.
    pub fn files(&self) -> Files {
        let sphere = self.sphere.map(|sphere| FileSphere { is_mesh: sphere.is_mesh, eye: sphere.left_eye() });
        Files { video: self.video.clone(), sphere, audio: self.audio.clone() }
    }

    // A good name for an export, with the extension.
    pub fn file_name(&self, kind: ExportKind) -> String {
        let title: String = self.title.chars().take(LONGEST_NAME).collect();
        let options = Options { windows: true, truncate: false, replacement: "_" };
        let name = sanitize_with_options(title.trim(), options);
        let name = name.trim_matches(|c: char| c.is_whitespace() || c == '.');
        let name = if name.is_empty() { self.id.as_str() } else { name };
        format!("{name}.{}", kind.extension(self))
    }
}

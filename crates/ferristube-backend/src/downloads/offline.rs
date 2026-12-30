use anyhow::{Context, Error, Result};
use ferristube_downloads::Saved;
use ferristube_gpui_sys::SYSTEM;
use ferristube_innertube::{AudioFormat, OfflineCaptions, OfflineVideo, Player, Refused, VideoFormat};
use ferristube_player::{Options, Playback};
use reqwest::Error as RequestError;

use crate::Backend;

const SOUND: &str = "Audio only";

// A download, as if YouTube had answered with it.
pub struct Offline {
    pub player: Player,
    pub video: VideoFormat,
    pub audio: AudioFormat,
}

impl Offline {
    pub fn new(saved: &Saved) -> Result<Self> {
        let captions = saved.captions.iter().map(|captions| OfflineCaptions {
            id: captions.id.clone(),
            name: captions.name.clone(),
            language: captions.language.clone(),
            is_auto_generated: captions.is_auto_generated,
            is_right_to_left: captions.is_right_to_left,
        });
        let video = OfflineVideo {
            video_id: saved.id.to_string(),
            title: saved.title.clone(),
            duration: saved.duration,
            quality: saved.quality.clone(),
            loudness_db: saved.loudness_db,
            captions: captions.collect(),
            storyboard: saved.storyboard(),
        };
        let (mut format, audio) = video.formats();
        if saved.quality.is_none() {
            format.label = SOUND.into();
        }
        Ok(Self { player: Player::offline(video)?, video: format, audio })
    }
}

pub fn open_files(saved: &Saved, backend: &Backend, options: &Options) -> Result<Playback> {
    let client = backend.youtube.client().clone();
    let mut files = saved.files();
    files.sphere = files.sphere.filter(|_| SYSTEM.has_spheres);
    Playback::open_files(&backend.runtime, client, files, options).context("opening the files")
}

// Whether YouTube couldn't be asked, and didn't say no.
pub fn is_unreachable(error: &Error) -> bool {
    !error.is::<Refused>() && error.chain().any(|cause| cause.downcast_ref::<RequestError>().is_some())
}

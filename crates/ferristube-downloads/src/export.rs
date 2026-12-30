use std::fs;
use std::io::{Error as IoError, ErrorKind};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};

use tempfile::Builder;

use crate::captions::{SavedCue, subtitles};
use crate::comments::SavedComment;
use crate::disk::Disk;
use crate::problem::{Problem, ProblemKind};
use crate::remux::{Format, Remux, SubtitleTrack};
use crate::saved::Saved;
use crate::sidecar::write_details;
use crate::site::Container;

// The end of an MP4 file, where its index goes, grows with the length of the video.
const OVERHEAD: u64 = 16 << 20;

#[derive(Clone, Debug)]
pub struct ExportTarget {
    pub path: PathBuf,
    pub kind: ExportKind,
    pub overwrite: bool,
    // Also writes what is known about the video into a file beside it.
    pub with_details: bool,
}

#[derive(Clone, Debug)]
pub struct Exported {
    pub path: PathBuf,
    // Why the details aren't beside it, if they were wanted. The file itself is fine.
    pub problem: Option<Problem>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExportKind {
    // MP4 if every player can read these codecs in one, or else MKV.
    Video,
    Mp4,
    Mkv,
    // M4A or Opus, whichever YouTube sent.
    Audio,
}

impl ExportKind {
    pub fn extension(self, saved: &Saved) -> &'static str {
        match self.format(saved) {
            Format::Mp4 => "mp4",
            Format::Matroska if saved.video.is_none() => "mka",
            Format::Matroska => "mkv",
            Format::M4a => "m4a",
            Format::Opus => "opus",
        }
    }

    fn format(self, saved: &Saved) -> Format {
        let is_mp4 = |container| container == Container::Mp4;
        match self {
            _ if saved.video.is_none() && self != Self::Mkv => Self::audio_format(saved),
            Self::Audio => Self::audio_format(saved),
            Self::Mp4 => Format::Mp4,
            Self::Mkv => Format::Matroska,
            // VP9 and Opus can go into an MP4 file too, but the players of Windows, macOS and TVs often fail on that.
            Self::Video if saved.video_container.is_some_and(is_mp4) && is_mp4(saved.audio_container) => Format::Mp4,
            Self::Video => Format::Matroska,
        }
    }

    fn audio_format(saved: &Saved) -> Format {
        match saved.audio_container {
            Container::Mp4 => Format::M4a,
            Container::WebM => Format::Opus,
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct ExportProgress(Arc<Shared>);

#[derive(Debug, Default)]
struct Shared {
    permille: AtomicU32,
    is_cancelled: AtomicBool,
}

impl ExportProgress {
    // From 0 to 1.
    pub fn fraction(&self) -> f32 {
        self.0.permille.load(Relaxed) as f32 / 1000.0
    }

    pub fn cancel(&self) {
        self.0.is_cancelled.store(true, Relaxed);
    }

    pub(crate) fn is_cancelled(&self) -> bool {
        self.0.is_cancelled.load(Relaxed)
    }

    pub(crate) fn report(&self, fraction: f64) {
        self.0.permille.store((fraction.clamp(0.0, 1.0) * 1000.0) as u32, Relaxed);
    }
}

pub fn export(
    saved: &Saved,
    target: &ExportTarget,
    root: &Path,
    disk: &Disk,
    progress: &ExportProgress,
) -> Result<Exported, Problem> {
    let from_io = |error: IoError| match error.kind() {
        ErrorKind::AlreadyExists => Problem::new(ProblemKind::FileExists, "There is already a file with this name."),
        ErrorKind::NotFound | ErrorKind::PermissionDenied => {
            Problem::new(ProblemKind::Export, "Can't save there. Pick another folder.")
        }
        _ => Problem::from_io(&error),
    };
    let folder = target.path.parent().filter(|folder| !folder.as_os_str().is_empty());
    let folder = folder.ok_or_else(|| from_io(ErrorKind::NotFound.into()))?;
    let is_own = folder.canonicalize().and_then(|folder| Ok(folder.starts_with(root.canonicalize()?)));
    if is_own.map_err(from_io)? {
        return Err(Problem::new(ProblemKind::Export, "FerrisTube keeps its downloads there. Pick another folder."));
    }
    if !target.overwrite && fs::symlink_metadata(&target.path).is_ok() {
        return Err(from_io(ErrorKind::AlreadyExists.into()));
    }
    let format = target.kind.format(saved);
    let video = saved.video.as_deref().filter(|_| matches!(format, Format::Mp4 | Format::Matroska));
    let size = |path: &Path| path.metadata().map_or(0, |metadata| metadata.len());
    disk.check(folder, video.map_or(0, size) + size(&saved.audio) + OVERHEAD)?;

    let file = Builder::new().prefix(".ferristube-").suffix(".tmp").tempfile_in(folder).map_err(from_io)?;
    // Only the name is needed. It's deleted if something fails from here on.
    let file = file.into_temp_path();
    let remux = Remux {
        format,
        video,
        audio: &saved.audio,
        thumbnail: saved.thumbnail.as_deref(),
        subtitles: if video.is_some() { read_subtitles(saved) } else { Vec::new() },
        saved,
    };
    remux.write(&file, progress)?;
    let kept = if target.overwrite { file.persist(&target.path) } else { file.persist_noclobber(&target.path) };
    kept.map_err(|error| from_io(error.error))?;
    let details = target.with_details.then(|| {
        let comments = saved.info.comments.as_deref().map(|name| saved.folder.read_json(name)).transpose()?;
        let comments: Vec<SavedComment> = comments.unwrap_or_default();
        write_details(saved, &comments, &target.path)
    });
    Ok(Exported { path: target.path.clone(), problem: details.and_then(Result::err) })
}

// The video is worth saving without the ones that are damaged.
fn read_subtitles(saved: &Saved) -> Vec<SubtitleTrack<'_>> {
    let mut tracks = Vec::new();
    for caption in &saved.caption_files {
        match saved.folder.read_json::<Vec<SavedCue>>(&caption.file) {
            Ok(cues) => tracks.push(SubtitleTrack { info: &caption.info, subtitles: subtitles(&cues) }),
            Err(problem) => log::warn!("saving a video without {}: {problem}", caption.file),
        }
    }
    tracks.retain(|track| !track.subtitles.is_empty());
    tracks
}

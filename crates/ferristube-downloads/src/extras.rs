use std::collections::HashSet;
use std::mem::take;

use anyhow::Error;
use futures::{StreamExt, stream};
use log::Level;

use crate::captions::SavedCue;
use crate::choice::Quality;
use crate::comments::FILE as COMMENTS;
use crate::download::{End, Job, Task, blocking};
use crate::info::Info;
use crate::manifest::{CaptionFile, CaptionInfo};
use crate::picture::extension;
use crate::problem::Problem;
use crate::site::{Details, SiteVideo};

pub const THUMBNAIL: &str = "thumbnail";
pub const CAPTIONS: &str = "captions";

const DETAILS: &str = "Description and chapters";
const PICTURES: &str = "Some pictures";
const AT_ONCE: usize = 4;

impl Job {
    pub async fn refill(&mut self) -> Result<(), End> {
        let video = self.find().await?;
        self.load_extras(&*video).await
    }

    // A video without its description or captions is still worth having.
    pub async fn load_extras(&mut self, video: &dyn SiteVideo) -> Result<(), End> {
        let before: HashSet<_> = self.manifest.extras().map(str::to_owned).collect();
        let was_missing = take(&mut self.manifest.missing);
        let is_new = !self.manifest.has_details || !was_missing.is_empty();
        let mut comments = None;
        if is_new {
            match self.or_stop(video.details()).await? {
                Ok(mut details) => {
                    comments = details.comments.take().filter(|_| self.manifest.wants_comments);
                    self.adopt(details);
                    self.manifest.has_details = true;
                    self.tell();
                }
                // The video may be gone. What is known about it stays.
                Err(error) if self.task == Task::Refill => return Err(Problem::from_site(&error).into()),
                // The ones from before the pause are still there. Only what was missing then still is.
                Err(error) if self.manifest.has_details => {
                    self.manifest.id.note(Level::Warn, format_args!("its details didn't load again: {error:#}"));
                    self.manifest.missing = was_missing;
                }
                Err(error) => self.miss(DETAILS, &error),
            }
        }
        if is_new && self.manifest.has_details {
            self.load_notes().await?;
        }
        if let Some(token) = comments {
            self.load_comments(video, &token).await?;
        }
        if is_new || self.manifest.thumbnail.is_none() {
            self.load_thumbnail(video).await?;
        }
        self.load_pictures(video).await?;
        self.load_captions(video).await?;
        self.tidy_up(before).await
    }

    fn adopt(&mut self, details: Details) {
        let manifest = &mut self.manifest;
        let names = [
            (&mut manifest.title, details.title),
            (&mut manifest.channel, details.channel),
            (&mut manifest.channel_id, details.channel_id),
        ];
        for (known, new) in names.into_iter().filter(|(_, new)| !new.is_empty()) {
            *known = new;
        }
        manifest.missing.extend(details.missing);
        let mut info = details.info;
        if manifest.choice.quality == Quality::AudioOnly {
            info.previews = None;
        }
        info.check();
        let known = manifest.info.edit();
        info.keep_from(take::<Info>(known));
        *known = info;
    }

    async fn load_notes(&mut self) -> Result<(), End> {
        let (community, id) = (self.community.clone(), self.manifest.id);
        let (title, length) = (self.manifest.title.clone(), self.manifest.duration);
        let notes = self.or_stop(community.notes(id, &title, length)).await?;
        let mut new = Info { segments: notes.segments, ..Info::default() };
        (new.dislikes, new.better_title) = (notes.dislikes, notes.better_title.filter(|title| !title.is_empty()));
        new.check();
        let known = self.manifest.info.edit();
        if !new.segments.is_empty() {
            known.segments = new.segments;
        }
        known.dislikes = new.dislikes.or(known.dislikes);
        known.better_title = new.better_title.or(known.better_title.take());
        Ok(())
    }

    async fn load_comments(&mut self, video: &dyn SiteVideo, token: &str) -> Result<(), End> {
        match self.or_stop(video.comments(token)).await? {
            Ok(comments) => {
                let folder = self.folder.clone();
                blocking(move || folder.write_json(COMMENTS, &comments)).await?;
                self.manifest.info.edit().comments = Some(COMMENTS.to_owned());
            }
            Err(error) => self.miss("Comments", &error),
        }
        Ok(())
    }

    async fn load_thumbnail(&mut self, video: &dyn SiteVideo) -> Result<(), End> {
        match self.or_stop(video.thumbnail()).await? {
            Ok(picture) => {
                let name = format!("{THUMBNAIL}.{}", extension(&picture).unwrap_or("jpg"));
                let (folder, file) = (self.folder.clone(), name.clone());
                blocking(move || folder.write_file(&file, &picture)).await?;
                self.manifest.thumbnail = Some(name);
            }
            Err(error) if self.manifest.thumbnail.is_some() => {
                self.manifest.id.note(Level::Warn, format_args!("keeping the old thumbnail: {error:#}"));
            }
            Err(error) => self.miss("Thumbnail", &error),
        }
        Ok(())
    }

    async fn load_pictures(&mut self, video: &dyn SiteVideo) -> Result<(), End> {
        let info = self.manifest.info.edit();
        let wanted: Vec<_> = info
            .places()
            .filter(|(_, picture)| picture.file.is_none())
            .map(|(name, picture)| (name, picture.address.clone()))
            .collect();
        if wanted.is_empty() {
            return Ok(());
        }
        let (id, folder) = (self.manifest.id, &self.folder.clone());
        let load = |(name, address): (String, String)| async move {
            let bytes = video.picture(&address).await?;
            let Some((bytes, extension)) = bytes.and_then(|bytes| extension(&bytes).map(|it| (bytes, it))) else {
                id.note(Level::Debug, format_args!("a picture is missing"));
                return Ok(None);
            };
            let (folder, file) = (folder.clone(), format!("{name}.{extension}"));
            let written = file.clone();
            blocking(move || folder.write_file(&written, &bytes)).await?;
            Ok::<_, Error>(Some((name, file)))
        };
        let loading = stream::iter(wanted).map(load).buffer_unordered(AT_ONCE).collect::<Vec<_>>();
        let mut failure = None;
        for loaded in self.or_stop(loading).await? {
            match loaded {
                Ok(Some((name, file))) => {
                    if let Some((_, picture)) = self.manifest.info.edit().places().find(|(place, _)| *place == name) {
                        picture.file = Some(file);
                    }
                }
                Ok(None) => {}
                Err(error) => failure = Some(error),
            }
        }
        if let Some(error) = failure {
            match error.downcast::<Problem>() {
                Ok(problem) => return Err(problem.into()),
                Err(error) => self.miss(PICTURES, &error),
            }
        }
        Ok(())
    }

    async fn load_captions(&mut self, video: &dyn SiteVideo) -> Result<(), End> {
        let offer = video.offer();
        let track = self.manifest.audio_track.as_ref().and_then(|audio| audio.track.as_ref());
        let audio = offer.audios.iter().find(|audio| audio.track.as_ref() == track);
        let choice = self.manifest.choice.captions.clone();
        for wanted in audio.into_iter().flat_map(|audio| offer.captions(&choice, audio)) {
            if self.manifest.captions.iter().any(|caption| caption.info.id == wanted.id) {
                continue;
            }
            match self.or_stop(video.captions(&wanted.id)).await? {
                Ok(cues) => {
                    let file = format!("{CAPTIONS}-{}.json", self.manifest.captions.len());
                    let (folder, name) = (self.folder.clone(), file.clone());
                    blocking(move || {
                        let cues: Vec<_> = cues.into_iter().map(SavedCue::from).collect();
                        folder.write_json(&name, &cues)
                    })
                    .await?;
                    let info = CaptionInfo {
                        id: wanted.id.clone(),
                        name: wanted.name.clone(),
                        language: wanted.language.clone(),
                        is_auto_generated: wanted.is_auto_generated,
                        is_right_to_left: wanted.is_right_to_left,
                    };
                    self.manifest.captions.push(CaptionFile { file, info });
                }
                Err(error) => self.miss(&format!("Captions ({})", wanted.name), &error),
            }
        }
        Ok(())
    }

    fn miss(&mut self, what: &str, error: &Error) {
        self.manifest.id.note(Level::Warn, format_args!("{what}: {error:#}"));
        if !self.manifest.missing.iter().any(|missing| missing == what) {
            self.manifest.missing.push(what.to_owned());
        }
    }

    async fn tidy_up(&mut self, before: HashSet<String>) -> Result<(), End> {
        let mut gone = before;
        self.manifest.extras().for_each(|name| {
            gone.remove(name);
        });
        let (folder, manifest) = (self.folder.clone(), self.manifest.clone());
        self.manifest.extras_size = blocking(move || Ok(folder.size_of(&manifest))).await?;
        self.write_manifest().await?;
        let folder = self.folder.clone();
        Ok(blocking(move || gone.iter().try_for_each(|name| folder.remove_file(name))).await?)
    }
}

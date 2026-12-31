use std::fs::File;
use std::io::{Seek, SeekFrom, Write};
use std::mem::take;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::time::Duration;

use anyhow::{Error, Result as AnyResult, ensure};
use ferristube_player::{LARGEST_PART, Location, StreamPart, StreamRefused};
use log::Level;
use reqwest::{Client, StatusCode};
use tokio::sync::{mpsc, watch};
use tokio::task::spawn_blocking;
use tokio::time::{Instant, sleep, sleep_until};

use crate::choice::{AudioChoice, Offer, Quality};
use crate::disk::Disk;
use crate::manifest::{AudioInfo, Manifest, MediaFile};
use crate::problem::{Problem, ProblemKind};
use crate::site::{Community, Container, Site, SiteStream, SiteVideo, Track};
use crate::store::Folder;

const BUFFER: usize = 1 << 20;
const MAX_ATTEMPTS: u32 = 4;
// Addresses last for hours. More of them in one go means that something is wrong.
const MAX_NEW_ADDRESSES: u32 = 3;

#[derive(Default)]
pub struct Progress {
    pub saved: AtomicU64,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Task {
    Download,
    // Only what goes with the video, for one that is finished.
    Refill,
}

pub struct Job {
    pub task: Task,
    pub manifest: Manifest,
    pub folder: Folder,
    // From an earlier try. Its addresses may have expired.
    pub found: Option<Arc<dyn SiteVideo>>,
    pub site: Arc<dyn Site>,
    pub community: Arc<dyn Community>,
    pub client: Client,
    pub disk: Disk,
    pub progress: Arc<Progress>,
    pub stop: watch::Receiver<bool>,
    pub news: mpsc::UnboundedSender<Box<Manifest>>,
}

pub struct Done {
    pub manifest: Manifest,
    pub found: Option<Arc<dyn SiteVideo>>,
    pub result: Result<(), End>,
}

pub enum End {
    Stopped,
    Failed(Problem),
}

impl From<Problem> for End {
    fn from(problem: Problem) -> Self {
        Self::Failed(problem)
    }
}

#[derive(Clone, Copy)]
enum Part {
    Video,
    Audio,
}

enum FetchEnd {
    Refused(StatusCode),
    // Bytes of another file must not follow what's already saved.
    Changed,
    Network(Error),
    End(End),
}

impl From<Error> for FetchEnd {
    fn from(error: Error) -> Self {
        match error.downcast_ref::<StreamRefused>() {
            Some(refused) => Self::Refused(refused.0),
            None => Self::Network(error),
        }
    }
}

impl From<Problem> for FetchEnd {
    fn from(problem: Problem) -> Self {
        Self::End(problem.into())
    }
}

pub async fn blocking<T: Send + 'static>(
    work: impl FnOnce() -> Result<T, Problem> + Send + 'static,
) -> Result<T, Problem> {
    spawn_blocking(work).await.unwrap_or_else(|error| {
        log::error!("downloads: {error}");
        Err(Problem::closed())
    })
}

impl Job {
    pub async fn run(mut self) -> Done {
        let result = match self.task {
            Task::Download => self.download().await,
            Task::Refill => self.refill().await,
        };
        Done { manifest: self.manifest, found: self.found, result }
    }

    async fn download(&mut self) -> Result<(), End> {
        let mut is_new = self.found.is_none();
        let video = self.find().await?;
        let parts = self.prepare(&*video).await?;
        self.check_space().await?;
        self.load_extras(&*video).await?;
        self.tell();
        drop(video);
        for (part, track) in parts {
            self.save(part, &track, &mut is_new).await?;
        }
        Ok(())
    }

    pub fn tell(&self) {
        self.progress.saved.store(self.manifest.saved(), Relaxed);
        // Nobody listens any more when the app closes.
        let _ = self.news.send(Box::new(self.manifest.clone()));
    }

    pub async fn or_stop<T>(&mut self, work: impl Future<Output = T>) -> Result<T, End> {
        let mut stop = self.stop.clone();
        tokio::select! {
            biased;
            _ = stop.wait_for(|stop| *stop) => Err(End::Stopped),
            result = work => Ok(result),
        }
    }

    pub async fn find(&mut self) -> Result<Arc<dyn SiteVideo>, End> {
        if let Some(found) = &self.found {
            return Ok(found.clone());
        }
        let (site, id) = (self.site.clone(), self.manifest.id);
        let found = self
            .or_stop(site.video(id, self.manifest.has_agreed))
            .await?
            .map_err(|error| Problem::from_site(&error))?;
        self.found = Some(found.clone());
        Ok(found)
    }

    async fn prepare(&mut self, video: &dyn SiteVideo) -> Result<Vec<(Part, Track)>, End> {
        let offer = video.offer();
        // The page's title is the better one: a TV isn't always told.
        if self.manifest.title.is_empty() {
            self.manifest.title.clone_from(&offer.title);
        }
        self.manifest.duration = offer.duration;
        let parts = self.tracks(offer)?;
        for (part, track) in &parts {
            let stream = self.stream(video, track).await?;
            self.expect(*part, track, &stream).await?;
        }
        self.write_manifest().await?;
        self.tell();
        Ok(parts)
    }

    // What an earlier try began with goes on, even if YouTube has something better by now.
    fn tracks(&mut self, offer: &Offer) -> Result<Vec<(Part, Track)>, Problem> {
        let quality = match (&self.manifest.choice.quality, &self.manifest.video) {
            (Quality::UpTo(_), Some(MediaFile { label: Some(label), .. }))
                if offer.videos.iter().any(|video| video.label == *label) =>
            {
                Quality::Exact(label.clone())
            }
            (quality, _) => quality.clone(),
        };
        let audio = match &self.manifest.audio_track {
            Some(AudioInfo { track: Some(id), .. })
                if offer.audios.iter().any(|audio| audio.track.as_ref() == Some(id)) =>
            {
                AudioChoice::Track(id.clone())
            }
            _ => self.manifest.choice.audio.clone(),
        };
        let (video, audio) = (offer.video(&quality)?, offer.audio(&audio)?);
        self.manifest.loudness_db = audio.loudness_db;
        self.manifest.audio_track =
            Some(AudioInfo { track: audio.track.clone(), name: audio.name.clone(), language: audio.language.clone() });
        let video = video.map(|video| (Part::Video, Track::Video(video.label.clone())));
        Ok(video.into_iter().chain([(Part::Audio, Track::Audio(audio.track.clone()))]).collect())
    }

    async fn stream(&mut self, video: &dyn SiteVideo, track: &Track) -> Result<SiteStream, End> {
        self.or_stop(video.stream(track)).await?.map_err(|error| Problem::from_site(&error).into())
    }

    // Starts over if this isn't the file that the saved bytes are from.
    async fn expect(&mut self, part: Part, track: &Track, stream: &SiteStream) -> Result<(), End> {
        let (label, name, extension) = match track {
            Track::Video(label) => (Some(label.clone()), "video", ["mp4", "webm"]),
            Track::Audio(_) => (None, "audio", ["m4a", "webm"]),
        };
        let is_known = |known: Option<u64>, now| known.is_none() || now == known;
        if let Some(media) = self.media(part)
            && media.stream == stream.id
            && media.container == stream.container
            && (stream.size.is_none() || is_known(media.size, stream.size))
        {
            media.size = media.size.or(stream.size);
            media.sphere = stream.sphere;
            return Ok(());
        }
        let new = MediaFile {
            name: format!("{name}.{}", extension[usize::from(stream.container == Container::WebM)]),
            label,
            sphere: stream.sphere,
            stream: stream.id.clone(),
            container: stream.container,
            size: stream.size,
            saved: 0,
        };
        let old = match part {
            Part::Video => self.manifest.video.replace(new),
            Part::Audio => self.manifest.audio.replace(new),
        };
        if let Some(old) = old {
            self.manifest.id.note(Level::Info, format_args!("YouTube has another file now, starting over"));
            let folder = self.folder.clone();
            blocking(move || folder.remove_file(&old.name)).await?;
        }
        Ok(())
    }

    fn media(&mut self, part: Part) -> Option<&mut MediaFile> {
        match part {
            Part::Video => self.manifest.video.as_mut(),
            Part::Audio => self.manifest.audio.as_mut(),
        }
    }

    // How much is saved, and the size if it's known.
    fn state(&mut self, part: Part) -> (u64, Option<u64>) {
        self.media(part).map_or((0, None), |media| (media.saved, media.size))
    }

    pub async fn write_manifest(&self) -> Result<(), Problem> {
        let (folder, manifest) = (self.folder.clone(), self.manifest.clone());
        blocking(move || folder.write_manifest(&manifest)).await
    }

    async fn check_space(&self) -> Result<(), Problem> {
        let media = self.manifest.video.iter().chain(&self.manifest.audio);
        let missing = media.map(|media| media.size.unwrap_or(media.saved).saturating_sub(media.saved)).sum();
        let (folder, disk) = (self.folder.clone(), self.disk.clone());
        blocking(move || disk.check(folder.path(), missing)).await
    }

    async fn save(&mut self, part: Part, track: &Track, is_new: &mut bool) -> Result<(), End> {
        let mut stream = self.address(part, track).await?;
        let mut file = self.open(part).await?;
        let (mut attempts, mut new_addresses, mut has_changed, mut has_delivered) = (0, 0, false, false);
        loop {
            let (before, size) = self.state(part);
            if size == Some(before) {
                return Ok(());
            }
            self.check_space().await?;
            if let Some(at) = stream.location.available_at.filter(|&at| at > Instant::now()) {
                self.or_stop(sleep_until(at)).await?;
            }
            let fetched = self.fetch(&stream.location, &mut file, part).await;
            // Also after an error: every byte that came is one less to ask for.
            self.checkpoint(&mut file, part).await?;
            if self.state(part).0 > before {
                has_delivered = true;
                attempts = 0;
            }
            match fetched {
                Ok(()) if self.state(part).0 > before => {}
                Err(FetchEnd::End(end)) => return Err(end),
                Err(FetchEnd::Refused(StatusCode::TOO_MANY_REQUESTS)) => {
                    return Err(Problem::too_many_requests().into());
                }
                Err(FetchEnd::Changed | FetchEnd::Refused(StatusCode::RANGE_NOT_SATISFIABLE)) if !has_changed => {
                    has_changed = true;
                    self.manifest.id.note(Level::Info, format_args!("the size changed, starting over"));
                    self.found = None;
                    stream = self.address(part, track).await?;
                    if let Some(media) = self.media(part) {
                        (media.saved, media.size) = (0, None);
                    }
                    file = self.open(part).await?;
                }
                Err(FetchEnd::Changed | FetchEnd::Refused(StatusCode::RANGE_NOT_SATISFIABLE)) => {
                    let message = "This video keeps changing on YouTube. Try again later.";
                    return Err(Problem::new(ProblemKind::KeepsChanging, message).into());
                }
                // A new address that never worked is a refusal, not an address that expired.
                Err(FetchEnd::Refused(_)) if (has_delivered || !*is_new) && new_addresses < MAX_NEW_ADDRESSES => {
                    new_addresses += 1;
                    (*is_new, has_delivered) = (true, false);
                    self.found = None;
                    stream = self.address(part, track).await?;
                    file = self.open(part).await?;
                }
                Err(FetchEnd::Refused(status)) => {
                    let message = format!("YouTube refused this download (HTTP {}). Try again later.", status.as_u16());
                    return Err(Problem::new(ProblemKind::StreamRefused, message).into());
                }
                ended => {
                    attempts += 1;
                    if let Err(FetchEnd::Network(error)) = ended {
                        self.manifest.id.note(Level::Warn, format_args!("it failed (attempt {attempts}): {error:#}"));
                    }
                    if attempts >= MAX_ATTEMPTS {
                        return Err(Problem::network().into());
                    }
                    self.or_stop(sleep(Duration::from_millis(250 << attempts))).await?;
                }
            }
        }
    }

    async fn address(&mut self, part: Part, track: &Track) -> Result<SiteStream, End> {
        let video = self.find().await?;
        let stream = self.stream(&*video, track).await?;
        self.expect(part, track, &stream).await?;
        Ok(stream)
    }

    async fn open(&mut self, part: Part) -> Result<File, End> {
        let Some(media) = self.media(part) else { return Err(Problem::not_found().into()) };
        let (name, saved) = (media.name.clone(), media.saved);
        let folder = self.folder.clone();
        let (file, saved) = blocking(move || folder.open_media(&name, saved)).await?;
        if let Some(media) = self.media(part) {
            media.saved = saved;
        }
        self.write_manifest().await?;
        self.progress.saved.store(self.manifest.saved(), Relaxed);
        Ok(file)
    }

    // Gets the next part of the stream.
    async fn fetch(&mut self, location: &Location, file: &mut File, part: Part) -> Result<(), FetchEnd> {
        let (from, size) = self.state(part);
        let last = size.map_or(u64::MAX, |size| size - 1);
        let to = (from + LARGEST_PART - 1).min(last);
        let client = self.client.clone();
        let opened = self.or_stop(StreamPart::open(&client, location, from, to)).await.map_err(FetchEnd::End)?;
        let mut incoming = opened?;
        if size.is_some_and(|size| size != incoming.size) {
            return Err(FetchEnd::Changed);
        }
        if size.is_none() {
            if let Some(media) = self.media(part) {
                media.size = Some(incoming.size);
            }
            self.check_space().await?;
            self.tell();
        }
        let mut writer = Writer {
            file,
            buffer: Vec::with_capacity(BUFFER),
            left: to.min(incoming.size.saturating_sub(1)) + 1 - from,
        };
        let received = loop {
            match self.or_stop(incoming.next()).await {
                Err(end) => break Err(FetchEnd::End(end)),
                Ok(Err(error)) => break Err(error.into()),
                Ok(Ok(None)) => break Ok(()),
                Ok(Ok(Some(bytes))) => {
                    let bytes = bytes.as_ref();
                    if let Err(error) = writer.take(bytes) {
                        break Err(error.into());
                    }
                    // A slow connection takes long to fill the buffer, and would seem to stand still until then.
                    self.progress.saved.fetch_add(bytes.len() as u64, Relaxed);
                }
            }
            if writer.buffer.len() >= BUFFER {
                self.write(&mut writer, part).await?;
            }
        };
        self.write(&mut writer, part).await?;
        received
    }

    async fn write(&mut self, writer: &mut Writer<'_>, part: Part) -> Result<(), Problem> {
        let written = writer.flush().await?;
        if let Some(media) = self.media(part) {
            media.saved += written;
        }
        Ok(())
    }

    async fn checkpoint(&mut self, file: &mut File, part: Part) -> Result<(), End> {
        let saved = self.state(part).0;
        let file = file.try_clone().map_err(|error| Problem::from_io(&error))?;
        let written = blocking(move || {
            // A write that failed halfway may have left a piece behind the saved part.
            let mut file = file;
            let cut = file.set_len(saved).and_then(|()| file.seek(SeekFrom::Start(saved)));
            cut.and_then(|_| file.sync_data()).map_err(|error| Problem::from_io(&error))
        });
        written.await?;
        Ok(self.write_manifest().await?)
    }
}

struct Writer<'a> {
    file: &'a mut File,
    buffer: Vec<u8>,
    // Of the bytes that were asked for.
    left: u64,
}

impl Writer<'_> {
    fn take(&mut self, bytes: &[u8]) -> AnyResult<()> {
        ensure!(bytes.len() as u64 <= self.left, "the server sent more than it was asked for");
        self.left -= bytes.len() as u64;
        self.buffer.extend_from_slice(bytes);
        Ok(())
    }

    async fn flush(&mut self) -> Result<u64, Problem> {
        if self.buffer.is_empty() {
            return Ok(0);
        }
        let mut file = self.file.try_clone().map_err(|error| Problem::from_io(&error))?;
        let buffer = take(&mut self.buffer);
        let write = move || {
            file.write_all(&buffer).map_err(|error| Problem::from_io(&error))?;
            Ok(buffer)
        };
        self.buffer = blocking(write).await?;
        let written = self.buffer.len() as u64;
        self.buffer.clear();
        Ok(written)
    }
}

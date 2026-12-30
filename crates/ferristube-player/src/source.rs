use std::collections::VecDeque;
use std::fs::File;
use std::io::{Read, Result as IoResult, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context, Result, bail, ensure};
use ferristube_video_sys::Sphere;
use ffmpeg_next::ffi::AVMediaType;
use parking_lot::{Condvar, Mutex};
use reqwest::Client;
use tokio::runtime::Handle;
use tokio::sync::Notify;
use tokio::task::{AbortHandle, spawn_blocking};
use tokio::time::{sleep, sleep_until};

use crate::demux::{Bytes, Demuxer};
use crate::fetch::{LARGEST_PART, Location, StreamPart, StreamRefused};
use crate::input::Input;
use crate::live::{LiveTrack, SegmentSource, Timeline};
use crate::sphere::{SphereFormat, read as read_sphere};

const KEPT_BEHIND: u64 = 2 << 20;
const KEPT_AHEAD: f64 = 40.0;
const MOST_AHEAD: u64 = 48 << 20;
// The heap gives a block this large back to Windows as soon as it's freed. Received pieces are
// copied because each one would keep the whole network buffer it was cut from.
const BLOCK: usize = 1 << 20;
const SHORT_SKIP: u64 = 512 << 10;
const MAX_ATTEMPTS: u32 = 4;

pub enum Place {
    // With what is known about a video that goes all around the person.
    Whole(Origin, Option<SphereFormat>),
    Live(LiveTrack, Arc<Timeline>),
}

pub enum Origin {
    Network(Location),
    File(PathBuf),
}

// Where a track comes from. The threads that read from it block, so others can interrupt them.
pub trait Source: Send + Sync {
    // Nothing for `start` is the live edge.
    fn open(self: Arc<Self>, kind: AVMediaType, start: Option<f64>) -> Result<Input>;
    // How the video is wrapped around the person, before `open`. Nothing for one that is flat.
    fn sphere(&self) -> Result<Option<Arc<Sphere>>> {
        Ok(None)
    }
    // Up to which second everything is there, in a video this long.
    fn buffered(&self, duration: f64) -> f64;
    fn is_waiting(&self) -> bool;
    fn failure(&self) -> Option<String>;
    fn interrupt(&self);
    // Also gives a failed download another try.
    fn resume(&self);
    fn is_closed(&self) -> bool;
    fn close(&self);
}

pub fn open(runtime: &Handle, client: Client, place: Place, kind: AVMediaType, least_ahead: u64) -> Arc<dyn Source> {
    match place {
        Place::Whole(origin, sphere) => Arc::new(HttpSource::open(runtime, client, origin, sphere, least_ahead)),
        Place::Live(track, timeline) => Arc::new(SegmentSource::open(runtime, client, track, kind, timeline)),
    }
}

pub struct HttpSource {
    shared: Arc<Shared>,
    sphere: Option<SphereFormat>,
    download: AbortHandle,
}

struct Shared {
    state: Mutex<State>,
    readable: Condvar,
    wanted: Notify,
    least_ahead: u64,
    is_local: bool,
}

#[derive(Default)]
struct State {
    // All but the last one are full.
    blocks: VecDeque<Vec<u8>>,
    start: u64,
    end: u64,
    position: u64,
    size: Option<u64>,
    duration: f64,
    restarts: u64,
    waiting: bool,
    interrupted: bool,
    closed: bool,
    error: Option<String>,
    // A read got as far as the data that `error` kept from arriving.
    has_failed: bool,
}

impl HttpSource {
    pub fn open(
        runtime: &Handle,
        client: Client,
        place: Origin,
        sphere: Option<SphereFormat>,
        least_ahead: u64,
    ) -> Self {
        let shared = Arc::new(Shared {
            state: Mutex::default(),
            readable: Condvar::new(),
            wanted: Notify::new(),
            least_ahead,
            is_local: matches!(place, Origin::File(_)),
        });
        let download = runtime.spawn(download(client, place, shared.clone())).abort_handle();
        Self { shared, sphere, download }
    }
}

impl Bytes for HttpSource {
    fn read(&self, out: &mut [u8]) -> Result<usize> {
        let mut state = self.shared.state.lock();
        loop {
            if state.interrupted || state.closed {
                bail!("the read was interrupted");
            }
            if state.position >= state.start && state.position < state.end {
                break;
            }
            if state.size.is_some_and(|size| state.position >= size) || out.is_empty() {
                return Ok(0);
            }
            if state.error.is_some() {
                state.has_failed = true;
                bail!("the download failed");
            }
            state.waiting = true;
            self.shared.readable.wait(&mut state);
            state.waiting = false;
        }

        let offset = (state.position - state.start) as usize;
        let mut skip = offset % BLOCK;
        let mut copied = 0;
        for block in state.blocks.iter().skip(offset / BLOCK) {
            let count = (block.len() - skip).min(out.len() - copied);
            out[copied..copied + count].copy_from_slice(&block[skip..skip + count]);
            copied += count;
            skip = 0;
            if copied == out.len() {
                break;
            }
        }
        state.position += copied as u64;
        state.trim();
        drop(state);
        self.shared.wanted.notify_one();
        Ok(copied)
    }

    fn seek(&self, position: u64) {
        let mut state = self.shared.state.lock();
        state.position = position;
        state.has_failed = false;
        let buffered = position >= state.start && position <= state.end + SHORT_SKIP;
        if !buffered {
            state.blocks.clear();
            state.start = position;
            state.end = position;
            state.restarts += 1;
            state.error = None;
        }
        drop(state);
        self.shared.wanted.notify_one();
    }

    fn size(&self) -> Result<u64> {
        let mut state = self.shared.state.lock();
        loop {
            if let Some(size) = state.size {
                return Ok(size);
            }
            if state.interrupted || state.closed {
                bail!("the read was interrupted");
            }
            if state.error.is_some() {
                state.has_failed = true;
                bail!("the download failed");
            }
            state.waiting = true;
            self.shared.readable.wait(&mut state);
            state.waiting = false;
        }
    }

    // The bitrate follows from this, and with it how much to keep ready.
    fn set_duration(&self, seconds: f64) {
        self.shared.state.lock().duration = seconds;
        self.shared.wanted.notify_one();
    }

    fn position(&self) -> u64 {
        self.shared.state.lock().position
    }

    fn is_interrupted(&self) -> bool {
        let state = self.shared.state.lock();
        state.interrupted || state.closed
    }

    fn failure(&self) -> Option<String> {
        let state = self.shared.state.lock();
        state.error.clone().filter(|_| state.has_failed)
    }
}

impl Source for HttpSource {
    fn open(self: Arc<Self>, kind: AVMediaType, _: Option<f64>) -> Result<Input> {
        Ok(Input::Whole(Demuxer::open(self, kind)?))
    }

    fn sphere(&self) -> Result<Option<Arc<Sphere>>> {
        self.sphere.map_or(Ok(None), |format| read_sphere(self, format))
    }

    fn buffered(&self, duration: f64) -> f64 {
        if self.shared.is_local {
            return duration;
        }
        let state = self.shared.state.lock();
        state.size.filter(|&size| size > 0).map_or(0.0, |size| state.end as f64 / size as f64 * duration)
    }

    fn is_waiting(&self) -> bool {
        self.shared.state.lock().waiting
    }

    fn failure(&self) -> Option<String> {
        Bytes::failure(self)
    }

    fn interrupt(&self) {
        self.shared.state.lock().interrupted = true;
        self.shared.readable.notify_all();
    }

    fn resume(&self) {
        let mut state = self.shared.state.lock();
        state.interrupted = false;
        state.error = None;
        state.has_failed = false;
        drop(state);
        self.shared.wanted.notify_one();
    }

    fn is_closed(&self) -> bool {
        self.shared.state.lock().closed
    }

    fn close(&self) {
        self.shared.state.lock().closed = true;
        self.shared.readable.notify_all();
        self.download.abort();
    }
}

impl Drop for HttpSource {
    fn drop(&mut self) {
        self.close();
    }
}

impl State {
    fn trim(&mut self) {
        while let Some(first) = self.blocks.front() {
            let after = self.start + first.len() as u64;
            if after + KEPT_BEHIND > self.position {
                break;
            }
            self.start = after;
            self.blocks.pop_front();
        }
    }

    fn append(&mut self, mut bytes: &[u8]) {
        self.end += bytes.len() as u64;
        while !bytes.is_empty() {
            if self.blocks.back().is_none_or(|last| last.len() == BLOCK) {
                self.blocks.push_back(Vec::with_capacity(BLOCK));
            }
            let Some(last) = self.blocks.back_mut() else { return };
            let (fitting, rest) = bytes.split_at(bytes.len().min(BLOCK - last.len()));
            last.extend_from_slice(fitting);
            bytes = rest;
        }
    }

    fn ahead(&self, least: u64) -> u64 {
        match self.size {
            Some(size) if self.duration > 0.0 => {
                ((size as f64 / self.duration * KEPT_AHEAD) as u64).clamp(least, MOST_AHEAD)
            }
            _ => least,
        }
    }
}

impl Shared {
    fn fail(&self, error: &anyhow::Error) {
        self.state.lock().error = Some(format!("{error:#}"));
        self.readable.notify_all();
    }

    fn set_size(&self, size: u64) {
        self.state.lock().size = Some(size);
        self.readable.notify_all();
    }

    // Returns false if something else is wanted by now.
    fn append(&self, bytes: &[u8], restarts: u64) -> bool {
        let mut state = self.state.lock();
        if state.restarts != restarts {
            return false;
        }
        state.append(bytes);
        drop(state);
        self.readable.notify_all();
        true
    }
}

enum Next {
    Fetch { from: u64, to: u64, restarts: u64 },
    Wait,
}

fn next(shared: &Shared) -> Next {
    let state = shared.state.lock();
    let done = state.size.is_some_and(|size| state.end >= size);
    let ahead = if shared.is_local { shared.least_ahead } else { state.ahead(shared.least_ahead) };
    let refill = (ahead / 4).min(LARGEST_PART);
    if done || state.error.is_some() || state.end + refill > state.position + ahead {
        return Next::Wait;
    }
    let last = state.size.map_or(u64::MAX, |size| size - 1);
    let to = (state.end + LARGEST_PART).min(state.position + ahead) - 1;
    Next::Fetch { from: state.end, to: to.min(last), restarts: state.restarts }
}

async fn download(client: Client, place: Origin, shared: Arc<Shared>) {
    if let Origin::Network(Location { available_at: Some(at), .. }) = place {
        sleep_until(at).await;
    }
    let mut attempts = 0;
    loop {
        let (from, to, restarts) = match next(&shared) {
            Next::Wait => {
                shared.wanted.notified().await;
                continue;
            }
            Next::Fetch { from, to, restarts } => (from, to, restarts),
        };
        let fetched = match &place {
            Origin::Network(location) => fetch(&client, location, &shared, from, to, restarts).await,
            Origin::File(path) => read_file(path, &shared, from, to, restarts).await.context("reading the saved file"),
        };
        match fetched {
            Ok(()) => attempts = 0,
            Err(error) => {
                attempts = (attempts + 1).min(MAX_ATTEMPTS);
                // The URL itself is a credential, and reqwest puts it in its errors.
                log::warn!("download failed (attempt {attempts}): {error:#}");
                // What's buffered may outlast the outage.
                let has_given_up = attempts == MAX_ATTEMPTS && shared.state.lock().waiting;
                if has_given_up || shared.is_local || error.is::<StreamRefused>() {
                    attempts = 0;
                    shared.fail(&error);
                } else {
                    sleep(Duration::from_millis(250 << attempts.min(MAX_ATTEMPTS - 1))).await;
                }
            }
        }
    }
}

async fn fetch(client: &Client, location: &Location, shared: &Shared, from: u64, to: u64, restarts: u64) -> Result<()> {
    let mut part = StreamPart::open(client, location, from, to).await?;
    shared.set_size(part.size);
    let mut is_empty = true;
    while let Some(chunk) = part.next().await? {
        let chunk = chunk.as_ref();
        is_empty &= chunk.is_empty();
        if !shared.append(chunk, restarts) {
            return Ok(());
        }
    }
    // Counted as a success, it would be asked for again at once, and for ever.
    ensure!(!is_empty, "the answer is empty");
    Ok(())
}

async fn read_file(path: &Path, shared: &Shared, mut from: u64, to: u64, restarts: u64) -> Result<()> {
    let file = path.to_owned();
    let (file, size) = spawn_blocking(move || {
        let file = File::open(file)?;
        let size = file.metadata()?.len();
        IoResult::Ok((Arc::new(file), size))
    })
    .await??;
    shared.set_size(size);
    while from <= to {
        let (file, count) = (file.clone(), (to - from + 1).min(BLOCK as u64));
        let block = spawn_blocking(move || {
            let mut file = &*file;
            file.seek(SeekFrom::Start(from))?;
            let mut block = Vec::with_capacity(count as usize);
            file.take(count).read_to_end(&mut block)?;
            IoResult::Ok(block)
        })
        .await??;
        if block.is_empty() || !shared.append(&block, restarts) {
            break;
        }
        from += block.len() as u64;
    }
    Ok(())
}

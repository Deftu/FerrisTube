use std::collections::VecDeque;
use std::sync::Arc;
use std::time::{Duration, Instant};

use anyhow::{Context, Error, Result, bail};
use ferristube_video_sys::{Colors, Gpu, Looks, Sphere, Texture, Visible, Watch, hardware_decoder, usual_adapter};
use ffmpeg_next::codec::decoder::Video as Decoder;
use ffmpeg_next::codec::threading::{Config as Threading, Type as ThreadingType};
use ffmpeg_next::codec::{Context as CodecContext, Flags as CodecFlags, Id};
use ffmpeg_next::ffi::AVMediaType;
use ffmpeg_next::format::Pixel;
use ffmpeg_next::frame::Video;
use ffmpeg_next::software::scaling::{Context as Scaler, Flags};
use ffmpeg_next::{Packet, codec, decoder};
use parking_lot::{Condvar, Mutex, MutexGuard};
use reqwest::Client;
use tokio::runtime::Handle;

use crate::clock::{Clock, VideoJob};
use crate::demux::Read;
use crate::eyes::Eyes;
use crate::file_colors::FileColors;
use crate::input::Input;
use crate::source::{self, Place, Source};

const LEAST_AHEAD: u64 = 8 << 20;
const QUEUE: usize = 6;
const NEEDED_AFTER_STALL: usize = 3;
// Shows a frame on the refresh closest to its time instead of the one after it.
const LEAD: f64 = 0.004;
const LATE: f64 = 0.1;
// How soon to look again for cut-outs that the graphics card is about to finish, if no picture wakes the thread.
const CUTTING: Duration = Duration::from_millis(4);
const MAX_FAILURES: u32 = 10;
const ADAPTER_TIMEOUT: Duration = Duration::from_secs(1);
// Windows needs a moment to bring a graphics card back.
const RECOVERY_ATTEMPTS: u32 = 20;
const RECOVERY_INTERVAL: Duration = Duration::from_millis(500);

#[derive(Clone)]
pub struct Frame {
    pub texture: Arc<Texture>,
    pub colors: Colors,
    // Nothing for an ordinary video.
    pub sphere: Option<Arc<Sphere>>,
}

#[derive(Clone, Debug, Default)]
pub struct Stats {
    pub codec: &'static str,
    pub is_hardware: bool,
    pub width: u32,
    pub height: u32,
    // Whether the picture goes all around the person.
    pub is_sphere: bool,
    pub frame_rate: f64,
    // As FFmpeg calls them, and so does YouTube. Empty if the video doesn't say.
    pub transfer: &'static str,
    pub primaries: &'static str,
    pub shown: u64,
    pub dropped: u64,
}

// The graphics adapter the window draws with, known once it has drawn.
#[derive(Default)]
pub struct Adapter {
    luid: Mutex<Option<i64>>,
    known: Condvar,
}

// The one that any video was drawn with last.
static LAST_ADAPTER: Mutex<Option<i64>> = Mutex::new(None);

impl Adapter {
    // For a video that nothing draws yet.
    pub fn guess(&self) {
        let last = *LAST_ADAPTER.lock();
        if let Some(luid) = last.or_else(usual_adapter) {
            self.report(luid);
        }
    }

    pub fn report(&self, luid: i64) {
        let mut current = self.luid.lock();
        if *current != Some(luid) {
            *current = Some(luid);
            *LAST_ADAPTER.lock() = Some(luid);
            self.known.notify_all();
        }
    }

    fn get(&self) -> Option<i64> {
        *self.luid.lock()
    }

    pub fn wake(&self) {
        let _luid = self.luid.lock();
        self.known.notify_all();
    }

    // After a second it gives up if it's needed, or a hidden window would hold back the sound.
    fn wait(&self, is_needed: impl Fn() -> bool, is_closed: impl Fn() -> bool) -> Option<i64> {
        let started = Instant::now();
        let mut luid = self.luid.lock();
        while luid.is_none() && !is_closed() && !(is_needed() && started.elapsed() >= ADAPTER_TIMEOUT) {
            self.known.wait_for(&mut luid, ADAPTER_TIMEOUT);
        }
        *luid
    }
}

pub struct VideoTrack {
    clock: Arc<Clock>,
    source: Arc<dyn Source>,
    queue: Mutex<Queue>,
    space: Condvar,
}

#[derive(Default)]
struct Queue {
    epoch: u64,
    frames: VecDeque<(f64, Frame)>,
    shown: Option<Frame>,
    // The first frame after a seek shows at once, even when paused.
    show_first: bool,
    needed: usize,
    ready: bool,
    active: bool,
    // Where the last picture ends, once everything is decoded.
    end: Option<f64>,
    failed: bool,
    stats: Stats,
}

impl VideoTrack {
    pub fn open(
        runtime: &Handle,
        client: Client,
        place: Place,
        clock: Arc<Clock>,
        adapter: Arc<Adapter>,
        watch: Arc<Watch>,
    ) -> Result<Arc<Self>> {
        let source = source::open(runtime, client, place, AVMediaType::AVMEDIA_TYPE_VIDEO, LEAST_AHEAD);
        clock.add_video_source(&source);
        let queue = Mutex::new(Queue { show_first: true, ..Queue::default() });
        let track = Arc::new(Self { clock, source, queue, space: Condvar::new() });
        let shared = track.clone();
        std::thread::Builder::new()
            .name("video".into())
            .spawn(move || {
                let worker = Worker {
                    track: shared,
                    adapter,
                    opened_adapter: None,
                    software: false,
                    recoveries: 0,
                    pipeline: None,
                    eyes: Eyes::new(watch),
                    told: None,
                };
                worker.run();
            })
            .context("starting the video thread")?;
        Ok(track)
    }

    pub fn activate(&self) {
        let mut queue = self.queue.lock();
        queue.active = true;
        self.clock.replace_video(queue.end);
        self.clock.control.set_video_ready(queue.ready);
    }

    pub fn close(&self) {
        {
            let mut queue = self.queue.lock();
            queue.active = false;
            queue.frames.clear();
        }
        self.source.close();
        self.space.notify_all();
        self.clock.wake();
    }

    pub fn reset(&self, epoch: u64) {
        let mut queue = self.queue.lock();
        if epoch <= queue.epoch {
            return;
        }
        queue.epoch = epoch;
        self.clear(&mut queue);
    }

    fn restart(&self, epoch: u64) {
        let mut queue = self.queue.lock();
        if queue.epoch == epoch {
            self.clear(&mut queue);
        }
    }

    fn clear(&self, queue: &mut Queue) {
        queue.frames.clear();
        queue.end = None;
        queue.failed = false;
        queue.show_first = true;
        queue.needed = 1;
        self.set_ready(queue, false);
        self.space.notify_all();
    }

    fn set_ready(&self, queue: &mut Queue, ready: bool) {
        queue.ready = ready;
        if queue.active {
            self.clock.control.set_video_ready(ready);
        }
    }

    pub fn shown(&self) -> Option<Frame> {
        self.queue.lock().shown.clone()
    }

    pub fn stats(&self) -> Stats {
        self.queue.lock().stats.clone()
    }

    pub fn is_sphere(&self) -> bool {
        self.queue.lock().stats.is_sphere
    }

    pub fn buffered(&self, duration: f64) -> f64 {
        self.source.buffered(duration)
    }

    pub fn is_picture_pending(&self) -> bool {
        let queue = self.queue.lock();
        let has_nothing_left = queue.end.is_some() && queue.frames.is_empty();
        queue.show_first && !queue.failed && !has_nothing_left && !self.source.is_closed()
    }

    // The picture went with its graphics device, and nothing is replacing it yet.
    pub fn has_lost_picture(&self) -> bool {
        let queue = self.queue.lock();
        let is_replaceable = !queue.show_first && !queue.failed && !self.source.is_closed();
        is_replaceable && queue.shown.as_ref().is_some_and(|frame| frame.texture.is_lost())
    }

    pub fn has_failed(&self) -> bool {
        self.queue.lock().failed
    }

    // Where the picture after the shown one is due.
    pub fn next_due(&self) -> Option<f64> {
        let queue = self.queue.lock();
        let is_steady = queue.ready && !queue.show_first && !queue.failed;
        queue.frames.front().filter(|_| is_steady).map(|(pts, _)| pts - LEAD)
    }

    pub fn has_caught_up(&self, position: f64) -> bool {
        let queue = self.queue.lock();
        queue.ready && (queue.end.is_some() || queue.frames.back().is_some_and(|(pts, _)| *pts >= position))
    }

    pub fn advance(&self, position: f64) -> bool {
        let mut queue = self.queue.lock();
        let changed = queue.advance(position);
        if queue.frames.is_empty() && queue.ready && queue.end.is_none() && self.source.is_waiting() {
            queue.needed = NEEDED_AFTER_STALL;
            self.set_ready(&mut queue, false);
            self.clock.control.run_dry();
        }
        drop(queue);
        if changed {
            self.space.notify_all();
        }
        changed
    }

    // A new quality that isn't on screen yet would show everything a second time. While the video is paused, nothing
    // that comes in changes.
    fn is_seen(&self) -> bool {
        self.clock.control.is_wanted() && self.queue.lock().active
    }

    // Returns false once the epoch is over.
    fn push(&self, epoch: u64, pts: f64, frame: Frame, eyes: &mut Eyes) -> bool {
        let mut queue = self.queue.lock();
        loop {
            if queue.epoch != epoch || self.source.is_closed() {
                return false;
            }
            if queue.frames.len() < QUEUE {
                break;
            }
            // Nothing asks for frames while the window is hidden.
            if queue.frames.front().is_some_and(|(pts, _)| pts + LATE < self.clock.position()) {
                queue.advance(self.clock.position());
                continue;
            }
            let is_paused = !self.clock.control.is_wanted();
            let mut timeout = Duration::from_millis(if is_paused { 1000 } else { 50 });
            let lets_go = is_paused && eyes.may_let_go();
            if eyes.are_busy() || lets_go {
                // The window's thread takes the lock too, and mustn't wait for this.
                MutexGuard::unlocked(&mut queue, || {
                    eyes.collect();
                    if lets_go {
                        eyes.let_go();
                    }
                });
                if queue.frames.len() < QUEUE || queue.epoch != epoch {
                    continue;
                }
                if eyes.are_busy() {
                    timeout = CUTTING;
                }
            }
            self.space.wait_for(&mut queue, timeout);
        }
        queue.frames.push_back((pts, frame));
        if !queue.ready && queue.frames.len() >= queue.needed {
            self.set_ready(&mut queue, true);
        }
        true
    }

    fn finish(&self, epoch: u64, end: f64) {
        let mut queue = self.queue.lock();
        if queue.epoch == epoch {
            queue.end = Some(end);
            self.set_ready(&mut queue, true);
            if queue.active {
                self.clock.end_video(epoch, end);
            }
        }
    }

    fn fail(&self, epoch: u64, error: &Error) {
        let mut queue = self.queue.lock();
        if queue.epoch != epoch {
            return;
        }
        queue.failed = true;
        self.set_ready(&mut queue, false);
        if queue.active {
            self.clock.fail_video(epoch, error);
        } else {
            log::warn!("the new quality didn't load: {error:#}");
        }
    }
}

impl Queue {
    fn advance(&mut self, position: f64) -> bool {
        let mut passed = 0;
        while let Some((pts, _)) = self.frames.front()
            && (self.show_first || *pts <= position + LEAD)
        {
            self.show_first = false;
            self.shown = self.frames.pop_front().map(|(_, frame)| frame);
            passed += 1;
        }
        if passed > 0 {
            self.stats.shown += 1;
            self.stats.dropped += passed - 1;
        }
        passed > 0
    }
}

struct Worker {
    track: Arc<VideoTrack>,
    adapter: Arc<Adapter>,
    opened_adapter: Option<i64>,
    software: bool,
    recoveries: u32,
    pipeline: Option<Pipeline>,
    eyes: Eyes,
    // What the log was last told about the pictures.
    told: Option<Told>,
}

#[derive(PartialEq)]
struct Told {
    codec: &'static str,
    size: [u32; 2],
    is_hardware: bool,
}

struct Pipeline {
    input: Input,
    decoder: Decoder,
    gpu: Gpu,
    colors: FileColors,
    converter: Converter,
    sphere: Option<Arc<Sphere>>,
}

enum Outcome {
    Done,
    // Decode again from the same place, with a new pipeline.
    Reopen,
    // As above, but on a graphics device that may take a while to come back.
    Recover,
}

impl Worker {
    fn run(mut self) {
        let mut done = 0;
        while let Some(mut job) = self.track.clock.next_video(done, &*self.track.source) {
            done = job.epoch;
            self.track.reset(job.epoch);
            loop {
                match self.play(&job) {
                    Ok(Outcome::Done) => break,
                    Ok(Outcome::Reopen) => {}
                    Ok(Outcome::Recover) => {
                        log::warn!("the graphics device is gone, opening it again");
                        self.software = false;
                        self.recoveries = RECOVERY_ATTEMPTS;
                    }
                    Err(_) if !self.track.clock.is_current_video(job.epoch) || self.track.source.is_closed() => break,
                    Err(error) if self.recoveries > 0 && self.track.source.failure().is_none() => {
                        log::warn!("the graphics device isn't back yet: {error:#}");
                        self.recoveries -= 1;
                        self.track.space.wait_for(&mut self.track.queue.lock(), RECOVERY_INTERVAL);
                    }
                    Err(error) => {
                        self.track.fail(job.epoch, &error.context("video"));
                        break;
                    }
                }
                self.pipeline = None;
                self.eyes.close();
                self.track.restart(job.epoch);
                job.place = job.place.map(|_| self.track.clock.position());
            }
        }
    }

    fn play(&mut self, job: &VideoJob) -> Result<Outcome> {
        if self.pipeline.as_ref().is_some_and(|pipeline| pipeline.gpu.is_lost()) {
            return Ok(Outcome::Recover);
        }
        if self.pipeline.is_none() {
            let track = &self.track;
            self.opened_adapter = self.adapter.wait(|| track.clock.control.is_wanted(), || track.source.is_closed());
            let opened = Pipeline::open(self.track.source.clone(), job.place, self.opened_adapter, &mut self.software);
            let is_worth_software = !self.software && self.recoveries == 0;
            match opened {
                Ok(pipeline) => self.pipeline = Some(pipeline),
                Err(error) if is_worth_software && !track.source.is_closed() && track.source.failure().is_none() => {
                    log::warn!("the hardware doesn't take this video, using software: {error:#}");
                    self.software = true;
                    return Ok(Outcome::Reopen);
                }
                Err(error) => return Err(error),
            }
        }
        let pipeline = self.pipeline.as_mut().context("no video track")?;
        let clock = &self.track.clock;
        clock.offer_duration(pipeline.input.duration());
        let time_base = f64::from(pipeline.input.time_base());
        let mut frame_rate = pipeline.input.frame_rate();
        let mut frame_time = if frame_rate > 0.0 { 1.0 / frame_rate } else { 0.0 };
        // Going to the very end still shows the last frame.
        let last_frame = pipeline.input.duration() - 1.5 * frame_time;
        let start = match job.place {
            Some(start) if last_frame > 0.0 => start.min(last_frame),
            Some(start) => start,
            None => clock.settle(pipeline.input.seek_to_edge()?),
        };
        if job.place.is_some() {
            pipeline.input.seek(start)?;
        }
        pipeline.decoder.flush();
        self.eyes.forget();

        let mut packet = Packet::empty();
        let mut decoded = Video::empty();
        let mut failures = 0;
        let mut last_push = Instant::now();
        let mut end = start;
        loop {
            let read = pipeline.input.read(&mut packet)?;
            let sent = match read {
                Read::Packet => pipeline.decoder.send_packet(&packet),
                Read::Changed | Read::Gap(_) | Read::End => pipeline.decoder.send_eof(),
                Read::Interrupted => return Ok(Outcome::Done),
            };
            if pipeline.gpu.is_lost() {
                return Ok(Outcome::Recover);
            }
            match (sent, &read) {
                (Ok(()), _) => {}
                (Err(error), Read::Changed | Read::End) => return Err(error).context("finishing the video"),
                (Err(error), _) if failures < MAX_FAILURES => {
                    log::warn!("skipping a damaged video packet: {error}");
                    failures += 1;
                }
                (Err(error), _) if self.software => return Err(error).context("decoding the video"),
                (Err(error), _) => {
                    log::warn!("hardware decoding failed, using software: {error}");
                    self.software = true;
                    return Ok(Outcome::Reopen);
                }
            }
            while pipeline.decoder.receive_frame(&mut decoded).is_ok() {
                let is_hardware = Gpu::is_hardware_frame(&decoded);
                pipeline.colors.correct(&mut decoded);
                if !is_hardware && !self.software {
                    if pipeline.gpu.is_lost() {
                        return Ok(Outcome::Recover);
                    }
                    log::info!("no hardware decoder for this video, using software");
                    self.software = true;
                    return Ok(Outcome::Reopen);
                }
                if self.adapter.get().is_some_and(|adapter| Some(adapter) != self.opened_adapter) {
                    self.software = false;
                    return Ok(Outcome::Reopen);
                }
                let pts = decoded.timestamp().unwrap_or(0) as f64 * time_base;
                end = end.max(pts + frame_time);
                if pts + frame_time <= start + 0.001 {
                    continue;
                }
                // The file's header can end before its last frame, and the clock stops there.
                clock.offer_duration(pts);
                let is_late = pts + LATE < clock.position();
                if is_late && last_push.elapsed() < Duration::from_millis(250) {
                    self.track.queue.lock().stats.dropped += 1;
                    continue;
                }
                let sphere = pipeline.sphere.clone();
                let colors = pipeline.colors.of(&decoded);
                let Visible { width, height, .. } = Visible::of(&decoded);
                let mut looks = None;
                // The flat picture of a video that goes all around the person looks like nothing on screen.
                if !self.eyes.are_closed() && sphere.is_none() {
                    self.eyes.collect();
                    if self.track.is_seen() {
                        self.eyes.follow(&pipeline.gpu);
                        looks = self.eyes.looks(pts, colors, [width, height]);
                    }
                }
                let converted = pipeline.converter.convert(&mut pipeline.gpu, &decoded, colors, sphere, looks);
                if pipeline.gpu.is_lost() {
                    return Ok(Outcome::Recover);
                }
                let frame = match converted {
                    Ok(frame) => frame,
                    Err(error) if failures < MAX_FAILURES => {
                        log::warn!("skipping a video frame: {error:#}");
                        failures += 1;
                        continue;
                    }
                    Err(error) if is_hardware => {
                        log::warn!("the hardware's pictures can't be shown, using software: {error:#}");
                        self.software = true;
                        return Ok(Outcome::Reopen);
                    }
                    Err(error) => return Err(error),
                };
                failures = 0;
                self.recoveries = 0;
                let told = Told { codec: codec_name(pipeline.decoder.id()), size: [width, height], is_hardware };
                if self.told.as_ref() != Some(&told) {
                    let who = if is_hardware { "the graphics card" } else { "the processor" };
                    log::info!("{who} decodes {} in {width}x{height}, {frame_rate:.0} fps", told.codec);
                    self.told = Some(told);
                }
                {
                    let stats = &mut self.track.queue.lock().stats;
                    stats.codec = codec_name(pipeline.decoder.id());
                    stats.is_hardware = is_hardware;
                    (stats.width, stats.height) = (width, height);
                    stats.is_sphere = pipeline.sphere.is_some();
                    stats.frame_rate = frame_rate;
                    stats.transfer = decoded.color_transfer_characteristic().name().unwrap_or_default();
                    stats.primaries = decoded.color_primaries().name().unwrap_or_default();
                }
                if !self.track.push(job.epoch, pts, frame, &mut self.eyes) {
                    return Ok(Outcome::Done);
                }
                last_push = Instant::now();
            }
            match read {
                Read::Changed => {
                    pipeline.decoder = open_decoder(&pipeline.input, &pipeline.gpu, self.software)?;
                    pipeline.colors = FileColors::new(&pipeline.input.parameters());
                    frame_rate = pipeline.input.frame_rate();
                    frame_time = if frame_rate > 0.0 { 1.0 / frame_rate } else { 0.0 };
                }
                Read::End => {
                    self.track.finish(job.epoch, end);
                    self.eyes.finish();
                    return Ok(Outcome::Done);
                }
                _ => {}
            }
        }
    }
}

impl Pipeline {
    // Sets `software` if there is no hardware to decode with.
    fn open(source: Arc<dyn Source>, start: Option<f64>, adapter: Option<i64>, software: &mut bool) -> Result<Self> {
        let sphere = source.sphere()?;
        let input = source.open(AVMediaType::AVMEDIA_TYPE_VIDEO, start)?;
        let gpu = Gpu::open(adapter)?;
        *software |= !gpu.decodes();
        let decoder = open_decoder(&input, &gpu, *software)?;
        let colors = FileColors::new(&input.parameters());
        Ok(Self { input, decoder, gpu, colors, converter: Converter::default(), sphere })
    }
}

fn open_decoder(input: &Input, gpu: &Gpu, software: bool) -> Result<Decoder> {
    let mut context = CodecContext::from_parameters(input.parameters())?;
    let codec = match (context.id(), software) {
        // FFmpeg's own AV1 decoder only works with hardware.
        (Id::AV1, true) => decoder::find_by_name("libdav1d"),
        (id, true) => decoder::find(id),
        (id, false) => hardware_decoder(id).map_or_else(|| decoder::find(id), decoder::find_by_name),
    };
    let codec = codec.context("FFmpeg has no decoder for this video")?;
    if software {
        context.set_threading(Threading { kind: ThreadingType::Frame, count: 0 });
        // Otherwise it leaves in some of what is cropped on the left, to keep its rows aligned.
        context.set_flags(CodecFlags::UNALIGNED);
    } else {
        context.set_threading(Threading { kind: ThreadingType::None, count: 1 });
        gpu.attach(&mut context);
    }
    let mut decoder = context.decoder();
    decoder.set_packet_time_base(input.time_base());
    decoder.open_as(codec).and_then(|opened| opened.video()).context("opening the video decoder")
}

#[derive(Default)]
struct Converter {
    scaler: Option<Scaler>,
    converted: Option<Video>,
    scratch: Vec<u8>,
}

impl Converter {
    fn convert(
        &mut self,
        gpu: &mut Gpu,
        frame: &Video,
        colors: Colors,
        sphere: Option<Arc<Sphere>>,
        looks: Option<Looks<'_>>,
    ) -> Result<Frame> {
        let texture = if Gpu::is_hardware_frame(frame) {
            gpu.copy(frame, looks)?
        } else if matches!(frame.format(), Pixel::NV12 | Pixel::P010LE) && has_even_sides(frame) {
            gpu.upload(frame, &mut self.scratch, looks)?
        } else {
            let converted = self.rescale(frame)?;
            gpu.upload(&converted, &mut self.scratch, looks).inspect(|_| self.converted = Some(converted))?
        };
        Ok(Frame { texture, colors, sphere })
    }

    // Into a picture with even sides, because each sample of chroma belongs to four pixels.
    fn rescale(&mut self, frame: &Video) -> Result<Video> {
        let (format, width, height) = (frame.format(), frame.width(), frame.height());
        if width == 0 || height == 0 {
            bail!("the frame is empty");
        }
        let target = if has_ten_bits(format) { Pixel::P010LE } else { Pixel::NV12 };
        let scaler = match &mut self.scaler {
            Some(scaler) => {
                scaler.cached(format, width, height, target, width, height, Flags::BILINEAR);
                scaler
            }
            none => none.insert(Scaler::get(format, width, height, target, width, height, Flags::BILINEAR)?),
        };
        let (full_width, full_height) = (width.next_multiple_of(2), height.next_multiple_of(2));
        let mut converted = self
            .converted
            .take()
            .filter(|old| (old.format(), old.width(), old.height()) == (target, full_width, full_height))
            .unwrap_or_else(|| Video::new(target, full_width, full_height));
        // The scaler would stretch the picture to fill it.
        converted.set_width(width);
        converted.set_height(height);
        let scaled = scaler.run(frame, &mut converted);
        converted.set_width(full_width);
        converted.set_height(full_height);
        scaled.context("converting a frame")?;
        repeat_edges(&mut converted, width as usize, height as usize);
        Ok(converted)
    }
}

fn has_even_sides(frame: &Video) -> bool {
    frame.width().is_multiple_of(2) && frame.height().is_multiple_of(2)
}

// Fills the last column and row of luma if the picture has one less. Chroma always covers them.
fn repeat_edges(frame: &mut Video, width: usize, height: usize) {
    let sample = if frame.format() == Pixel::P010LE { 2 } else { 1 };
    let (stride, row) = (frame.stride(0), width * sample);
    let luma = frame.data_mut(0);
    if !width.is_multiple_of(2) {
        for line in luma.chunks_exact_mut(stride).take(height) {
            line.copy_within(row - sample..row, row);
        }
    }
    if !height.is_multiple_of(2) {
        luma.copy_within((height - 1) * stride..height * stride, height * stride);
    }
}

// What software decoders give for 10 bits per colour with a quarter of the chroma.
fn has_ten_bits(format: Pixel) -> bool {
    format == Pixel::YUV420P10LE
}

fn codec_name(id: codec::Id) -> &'static str {
    match id {
        Id::AV1 => "AV1",
        Id::VP9 => "VP9",
        Id::H264 => "H.264",
        _ => id.name(),
    }
}

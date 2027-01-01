use std::sync::atomic::{AtomicBool, Ordering::*};
use std::sync::{Arc, OnceLock};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail};
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{
    Device, Error as StreamError, ErrorKind, FromSample, OutputCallbackInfo, SampleFormat, SizedSample, Stream,
    StreamConfig,
};
use rtrb::{Consumer, Producer, RingBuffer};

use crate::control::{Control, Cut, Splice, now_nanos};
use crate::tail::Tail;

pub type Frame = (f32, f32);

const PREBUFFER: Duration = Duration::from_millis(120);
const AHEAD: Duration = Duration::from_millis(600);
// Sound at a new speed waits behind the old one.
const CAPACITY: Duration = AHEAD.saturating_mul(2);
const GAIN_TIME: f32 = 0.008;
const FADE: f32 = 0.008;
// Long enough to find the same wave again in a deep voice.
const CROSSFADE: Duration = Duration::from_millis(10);
const LIMITER_RELEASE: f32 = 0.15;
// A running device keeps the computer awake.
const IDLE: Duration = Duration::from_secs(3);
const TRIAL: Duration = Duration::from_secs(1);
const SHORT_LIFE: Duration = Duration::from_secs(10);
const FIRST_RETRY: Duration = Duration::from_secs(1);
const LAST_RETRY: Duration = Duration::from_secs(16);

pub struct Output {
    control: Arc<Control>,
    line: Line,
    // Plays silence next to `line` until it has shown that it works.
    trial: Option<Line>,
    next_trial: Instant,
    retry: Duration,
    quick_losses: u32,
    idle_since: Option<Instant>,
}

impl Output {
    pub fn open(control: &Arc<Control>) -> Self {
        let mut output = Self {
            control: control.clone(),
            line: Line::open(control),
            trial: None,
            next_trial: Instant::now() + FIRST_RETRY,
            retry: FIRST_RETRY,
            quick_losses: 0,
            idle_since: None,
        };
        output.line.attach(control);
        output
    }

    // Gets a working device running for the sound that comes next.
    pub fn prepare(&mut self) {
        if self.line.state.is_lost() {
            match self.line.state.fault.get() {
                Some(fault) => log::info!("the sound device has changed or is gone: {fault}"),
                None => log::info!("the sound device has changed or is gone"),
            }
            self.trial = None;
            if self.line.opened.elapsed() > SHORT_LIFE {
                self.quick_losses = 0;
                self.retry = FIRST_RETRY;
            }
            self.quick_losses += 1;
            self.line = if self.quick_losses == 1 {
                Line::open(&self.control)
            } else {
                self.back_off();
                Line::silent(&self.control)
            };
            self.line.attach(&self.control);
        } else if let Some(trial) = self.trial.take_if(|trial| trial.has_passed()) {
            log::info!("sound is back");
            self.line = trial;
            self.line.attach(&self.control);
        }
        self.idle_since = None;
        self.line.resume();
    }

    // Returns true when the sound has to start again on another device.
    pub fn tend(&mut self, is_wanted: bool) -> bool {
        if !is_wanted {
            self.trial = None;
            if self.idle_since.get_or_insert_with(Instant::now).elapsed() > IDLE {
                self.line.pause();
            }
            return false;
        }
        self.idle_since = None;
        self.line.resume();
        self.line.state.is_lost() || (self.line.is_silent() && self.try_device())
    }

    fn try_device(&mut self) -> bool {
        match &self.trial {
            Some(trial) if trial.has_passed() => return true,
            Some(trial) if trial.state.is_lost() || trial.opened.elapsed() > 3 * TRIAL => {
                self.trial = None;
                self.back_off();
            }
            Some(_) => {}
            None if Instant::now() < self.next_trial => {}
            None => {
                self.next_trial = Instant::now() + FIRST_RETRY;
                if let Some(device) = cpal::default_host().default_output_device() {
                    match Line::on(&device, &self.control) {
                        Ok(line) => self.trial = Some(line),
                        Err(error) => {
                            self.back_off();
                            log::warn!("still without sound: {error:#}");
                        }
                    }
                }
            }
        }
        false
    }

    fn back_off(&mut self) {
        self.next_trial = Instant::now() + self.retry;
        self.retry = (self.retry * 2).min(LAST_RETRY);
    }

    pub fn is_running(&self) -> bool {
        self.line.is_running && !self.line.is_silent()
    }

    pub fn rate(&self) -> u32 {
        self.line.rate
    }

    pub fn written(&self) -> u64 {
        self.line.written
    }

    pub fn discard(&mut self) -> u64 {
        self.control.discard(self.line.written);
        self.line.written
    }

    // What comes next takes over at the moment of `from`, which the device hasn't got yet, or later.
    pub fn splice(&mut self, from: u64, ratio: f64) -> u64 {
        let at = self.line.written;
        self.line.begins = at;
        self.control.splice(Splice { at, from, ratio });
        at
    }

    pub fn write(&mut self, frames: &[Frame]) -> usize {
        let waiting = self.line.written - self.control.read.load(Acquire).max(self.line.begins);
        let room = self.line.ahead.saturating_sub(waiting as usize).min(frames.len());
        let (taken, _) = self.line.producer.push_partial_slice(&frames[..room]);
        self.line.written += taken.len() as u64;
        taken.len()
    }
}

struct Line {
    sink: Sink,
    producer: Producer<Frame>,
    state: Arc<LineState>,
    rate: u32,
    written: u64,
    // Where the sound begins that is being written.
    begins: u64,
    // How many frames of it may wait.
    ahead: usize,
    opened: Instant,
    is_running: bool,
}

enum Sink {
    Device(Stream),
    Silent(#[expect(dead_code, reason = "dropping it ends the thread")] Silence),
}

struct Silence {
    closed: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl Drop for Silence {
    // Waits for the thread, because the next line takes over `Control`.
    fn drop(&mut self) {
        self.closed.store(true, Release);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

#[derive(Default)]
struct LineState {
    // Until then the callback leaves `Control` to the line in use.
    attached: AtomicBool,
    called: AtomicBool,
    lost: AtomicBool,
    fault: OnceLock<StreamError>,
}

impl LineState {
    fn is_lost(&self) -> bool {
        self.lost.load(Acquire)
    }
}

impl Line {
    fn open(control: &Arc<Control>) -> Self {
        Self::on_device(control).unwrap_or_else(|error| {
            log::warn!("playing without sound: {error:#}");
            Self::silent(control)
        })
    }

    fn on_device(control: &Arc<Control>) -> Result<Self> {
        let device = cpal::default_host().default_output_device().context("no audio output device found")?;
        Self::on(&device, control)
    }

    fn on(device: &Device, control: &Arc<Control>) -> Result<Self> {
        let supported = device.default_output_config().context("reading the audio device's format")?;
        let config: StreamConfig = supported.config();
        let rate = config.sample_rate;
        let (callback, producer, state) = Callback::new(control, rate, config.channels.max(1) as usize);
        let stream = match supported.sample_format() {
            SampleFormat::F32 => callback.start::<f32>(device, config),
            SampleFormat::I32 => callback.start::<i32>(device, config),
            SampleFormat::I16 => callback.start::<i16>(device, config),
            SampleFormat::U8 => callback.start::<u8>(device, config),
            format => bail!("the audio device uses an unsupported format ({format})"),
        }?;
        stream.play().context("starting the audio device")?;
        log::info!("sound goes out with {rate} Hz, {} channels, {}", config.channels, supported.sample_format());
        Ok(Self::new(Sink::Device(stream), producer, state, rate))
    }

    // The clock follows the audio, so a machine without a device still needs something to consume it.
    fn silent(control: &Arc<Control>) -> Self {
        const RATE: u32 = 48_000;
        const PERIOD: Duration = Duration::from_millis(10);
        let (mut callback, producer, state) = Callback::new(control, RATE, 1);
        let closed = Arc::new(AtomicBool::new(false));
        let is_closed = closed.clone();
        let thread = std::thread::spawn(move || {
            let mut block = [0.0_f32; RATE as usize / 100];
            let mut next = Instant::now();
            while !is_closed.load(Acquire) {
                callback.fill(&mut block, Duration::ZERO);
                next += PERIOD;
                std::thread::sleep(next.saturating_duration_since(Instant::now()));
            }
        });
        Self::new(Sink::Silent(Silence { closed, thread: Some(thread) }), producer, state, RATE)
    }

    fn new(sink: Sink, producer: Producer<Frame>, state: Arc<LineState>, rate: u32) -> Self {
        let ahead = frames_in(AHEAD, rate);
        Self { sink, producer, state, rate, written: 0, begins: 0, ahead, opened: Instant::now(), is_running: true }
    }

    fn attach(&mut self, control: &Control) {
        self.written = control.attach(self.rate);
        self.begins = self.written;
        self.state.attached.store(true, Release);
    }

    fn is_silent(&self) -> bool {
        matches!(self.sink, Sink::Silent(_))
    }

    fn has_passed(&self) -> bool {
        self.opened.elapsed() > TRIAL && self.state.called.load(Acquire) && !self.state.is_lost()
    }

    fn pause(&mut self) {
        if let Sink::Device(stream) = &self.sink
            && self.is_running
        {
            self.is_running = false;
            if let Err(error) = stream.pause() {
                log::warn!("pausing the audio device: {error}");
            }
        }
    }

    fn resume(&mut self) {
        if let Sink::Device(stream) = &self.sink
            && !self.is_running
        {
            self.is_running = true;
            if let Err(error) = stream.play() {
                log::warn!("starting the audio device again: {error}");
                self.state.lost.store(true, Release);
            }
        }
    }
}

fn frames_in(time: Duration, rate: u32) -> usize {
    (u64::from(rate) * time.as_millis() as u64 / 1000) as usize
}

struct Callback {
    consumer: Consumer<Frame>,
    control: Arc<Control>,
    state: Arc<LineState>,
    channels: usize,
    prebuffer: usize,
    smoothing: f32,
    gain: f32,
    // What the limiter lets through. A boosted sound would clip without it.
    limit: f32,
    release: f32,
    // Goes from 0 to 1 and back, so that sound never starts or stops with a click.
    level: f32,
    step: f32,
    // The old sound, while one at another speed takes over.
    tail: Tail,
    cut: Cut,
}

impl Callback {
    fn new(control: &Arc<Control>, rate: u32, channels: usize) -> (Self, Producer<Frame>, Arc<LineState>) {
        let (producer, consumer) = RingBuffer::new(frames_in(CAPACITY, rate));
        let state = Arc::<LineState>::default();
        let callback = Self {
            consumer,
            control: control.clone(),
            state: state.clone(),
            channels,
            prebuffer: frames_in(PREBUFFER, rate),
            smoothing: 1.0 - (-1.0 / (GAIN_TIME * rate as f32)).exp(),
            gain: 0.0,
            limit: 1.0,
            release: 1.0 - (-1.0 / (LIMITER_RELEASE * rate as f32)).exp(),
            level: 0.0,
            step: 1.0 / (FADE * rate as f32),
            tail: Tail::new(frames_in(CROSSFADE, rate)),
            cut: Cut::default(),
        };
        (callback, producer, state)
    }

    fn start<T: SizedSample + FromSample<f32>>(mut self, device: &Device, config: StreamConfig) -> Result<Stream> {
        let state = self.state.clone();
        device
            .build_output_stream(
                config,
                move |out: &mut [T], info: &OutputCallbackInfo| {
                    let timestamp = info.timestamp();
                    self.fill(out, timestamp.playback.duration_since(timestamp.callback));
                },
                move |error| match error.kind() {
                    ErrorKind::Xrun | ErrorKind::RealtimeDenied => {}
                    _ => {
                        // Said later, by a thread that may wait.
                        let _ = state.fault.set(error);
                        state.lost.store(true, Release);
                    }
                },
                None,
            )
            .context("opening the audio device")
    }

    fn fill<T: SizedSample + FromSample<f32>>(&mut self, out: &mut [T], latency: Duration) {
        self.state.called.store(true, Release);
        if !self.state.attached.load(Acquire) {
            out.fill(T::EQUILIBRIUM);
            return;
        }
        let control = &*self.control;
        let mut read = control.read.load(Relaxed);
        let discard_until = control.discard_until();
        let mut stale = discard_until.map_or(0, |until| until.saturating_sub(read) as usize);
        stale = stale.min(self.consumer.slots());
        if stale > 0
            && self.level == 0.0
            && let Ok(chunk) = self.consumer.read_chunk(stale)
        {
            chunk.commit_all();
            read += stale as u64;
            control.read.store(read, Release);
            stale = 0;
        }

        let is_current = discard_until.is_some() && stale == 0;
        // Before the end, which may already be the new sound's.
        let mut splice = control.pending_splice().filter(|_| is_current);
        let end = control.end();
        let mut available = self.consumer.slots();
        if let Some(pending) = splice {
            let target = pending.target(read).min(end);
            let needed = (target + self.prebuffer as u64).min(end) - read;
            let is_fading = self.level > 0.0 && !(control.is_wanted() && control.is_ready());
            let old = (pending.at - read) as usize;
            if available as u64 >= needed
                && !is_fading
                && self.tail.is_over()
                && let Ok(chunk) = self.consumer.read_chunk(available)
            {
                let mut skipped = (target - read) as usize;
                if self.level > 0.0 {
                    skipped = self.tail.join(chunk.as_slices(), old, skipped);
                }
                chunk.commit(skipped);
                available -= skipped;
                read += skipped as u64;
                self.cut = Cut { to: read, length: skipped as u64 };
                control.anchor.store(read, now_nanos() + latency.as_nanos() as u64, self.cut);
                control.read.store(read, Release);
                control.end_splice(&pending);
                splice = None;
            } else {
                available = available.min(old);
            }
        }
        let ended = end != u64::MAX && splice.is_none();
        if is_current && !control.primed.load(Relaxed) && (ended || available >= self.prebuffer) {
            control.primed.store(true, Release);
        }

        let playing = is_current && control.is_wanted() && control.is_ready();
        let frames = out.len() / self.channels;
        let count = if playing {
            frames.min(available)
        } else {
            let fade = (self.level / self.step).ceil() as usize;
            fade.min(frames).min(if stale > 0 { stale } else { available })
        };
        let gain = control.gain();
        if self.level == 0.0 && count > 0 {
            self.gain = gain;
            self.tail.clear();
            control.started.store(read, Release);
        }
        let step = if playing { self.step } else { -self.step };
        // It also has to let go slowly, because a jump would click.
        let is_limited = gain > 1.0 || self.gain > 1.0 || self.limit < 0.999;
        let (sound, silence) = out.split_at_mut(count * self.channels);

        if let Ok(chunk) = self.consumer.read_chunk(count) {
            let (first, second) = chunk.as_slices();
            for (frame, &(left, right)) in sound.chunks_exact_mut(self.channels).zip(first.iter().chain(second)) {
                self.gain += (gain - self.gain) * self.smoothing;
                self.level = (self.level + step).clamp(0.0, 1.0);
                let gain = self.gain * self.level;
                let (left, right) = self.tail.mix((left, right));
                let (mut left, mut right) = (left * gain, right * gain);
                if is_limited {
                    let peak = left.abs().max(right.abs());
                    self.limit += (1.0 - self.limit) * self.release;
                    self.limit = self.limit.min(1.0 / peak.max(1.0));
                    (left, right) = (left * self.limit, right * self.limit);
                }
                match frame {
                    [mono] => *mono = T::from_sample((left + right) * 0.5),
                    [l, r, rest @ ..] => {
                        *l = T::from_sample(left);
                        *r = T::from_sample(right);
                        rest.fill(T::EQUILIBRIUM);
                    }
                    [] => {}
                }
            }
            chunk.commit_all();
        }
        silence.fill(T::EQUILIBRIUM);

        if count > 0 {
            control.anchor.store(read, now_nanos() + latency.as_nanos() as u64, self.cut);
            control.read.store(read + count as u64, Release);
        }
        if count < frames {
            self.level = 0.0;
            if playing && !ended {
                control.primed.store(false, Release);
                control.run_dry();
            }
        }
    }
}

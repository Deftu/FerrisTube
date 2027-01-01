use std::sync::Arc;
use std::sync::atomic::Ordering::Acquire;
use std::time::Duration;

use anyhow::{Context, Result};
use ffmpeg_next::codec::Context as CodecContext;
use ffmpeg_next::codec::decoder::Audio as Decoder;
use ffmpeg_next::ffi::AVMediaType;
use ffmpeg_next::filter::{self, Context as FilterContext, Graph};
use ffmpeg_next::frame::Audio as AudioFrame;
use ffmpeg_next::{Packet, Rational};
use reqwest::Client;
use tokio::runtime::Handle;

use crate::clock::{AudioJob, Clock, NextAudio, SAME_PLACE, Segment};
use crate::demux::Read;
use crate::input::Input;
use crate::output::{Frame, Output};
use crate::recent::Recent;
use crate::source::{Source, open};

const LEAST_AHEAD: u64 = 1 << 20;
// Opus needs about this much audio before a seek point to settle.
const PREROLL: f64 = 0.08;
const SLOWEST_ATEMPO: f64 = 0.5;
const TEND_INTERVAL: Duration = Duration::from_millis(500);
const SILENCE: [Frame; 480] = [(0.0, 0.0); 480];

pub fn spawn(clock: Arc<Clock>, runtime: Handle, client: Client) -> Result<()> {
    let worker = Worker { clock, runtime, client, source: None, track: None, output: None };
    std::thread::Builder::new()
        .name("audio".into())
        .spawn(move || worker.run())
        .context("starting the audio thread")?;
    Ok(())
}

struct Worker {
    clock: Arc<Clock>,
    runtime: Handle,
    client: Client,
    source: Option<Arc<dyn Source>>,
    track: Option<Track>,
    output: Option<Output>,
}

struct Track {
    input: Input,
    decoder: Decoder,
}

impl Worker {
    fn run(mut self) {
        let mut done = 0;
        loop {
            let is_wanted = self.clock.wants_sound();
            if self.output.as_mut().is_some_and(|output| output.tend(is_wanted)) {
                self.clock.restart_audio();
            }
            let is_running = self.output.as_ref().is_some_and(|output| is_wanted || output.is_running());
            let timeout = is_running.then_some(TEND_INTERVAL);
            let mut job = match self.clock.next_audio(done, self.source.as_deref(), is_wanted, timeout) {
                NextAudio::Job(job) => job,
                NextAudio::Tend => continue,
                NextAudio::Closed => return,
            };
            done = job.epoch;
            if let Some(location) = job.location.take() {
                self.track = None;
                let kind = AVMediaType::AVMEDIA_TYPE_AUDIO;
                let source = open(&self.runtime, self.client.clone(), location, kind, LEAST_AHEAD);
                self.clock.set_audio_source(&source, job.epoch);
                self.source = Some(source);
            }
            if let Err(error) = self.play(&mut job) {
                self.clock.fail_audio(job.epoch, &error.context("audio"));
            }
        }
    }

    fn play(&mut self, job: &mut AudioJob) -> Result<()> {
        if self.track.is_none() {
            let source = self.source.clone().context("no audio track")?;
            self.track = Some(Track::open(source, job.place)?);
        }
        let track = self.track.as_mut().context("no audio track")?;
        self.clock.offer_duration(track.input.duration());
        let preroll = if track.input.is_live() { 0.0 } else { PREROLL };
        match job.place {
            Some(start) => track.input.seek(start - preroll)?,
            None => {
                let edge = track.input.seek_to_edge()?;
                job.start = self.clock.settle(edge);
                if (job.start - edge).abs() > SAME_PLACE {
                    track.input.seek(job.start)?;
                }
            }
        }
        track.decoder.flush();

        let output = self.output.get_or_insert_with(|| Output::open(&self.clock.control));
        output.prepare();
        let Some(segment) = self.clock.begin_segment(job, output) else { return Ok(()) };

        let time_base = track.input.time_base();
        let mut writer = Writer {
            clock: &self.clock,
            epoch: job.epoch,
            output,
            segment,
            time_base,
            recent: Recent::new(time_base),
            filters: None,
            has_ended: false,
            filtered: AudioFrame::empty(),
        };
        let mut packet = Packet::empty();
        let mut decoded = AudioFrame::empty();
        loop {
            let read = track.input.read(&mut packet)?;
            let ended = match read {
                Read::Packet => {
                    if let Err(error) = track.decoder.send_packet(&packet) {
                        log::warn!("skipping a damaged audio packet: {error}");
                    }
                    false
                }
                Read::Changed | Read::Gap(_) | Read::End => {
                    track.decoder.send_eof().context("finishing the audio")?;
                    true
                }
                Read::Interrupted => return Ok(()),
            };
            while track.decoder.receive_frame(&mut decoded).is_ok() {
                if !writer.push(&mut decoded)? {
                    return Ok(());
                }
            }
            if !ended {
                continue;
            }
            if !writer.flush()? {
                return Ok(());
            }
            match read {
                Read::Changed => {
                    track.decoder = open_decoder(&track.input)?;
                    writer.change_format();
                }
                Read::Gap(end) => {
                    if writer.is_heard()? {
                        self.clock.skip_to(job.epoch, end);
                    }
                    return Ok(());
                }
                _ => return writer.finish(),
            }
        }
    }
}

impl Track {
    fn open(source: Arc<dyn Source>, start: Option<f64>) -> Result<Self> {
        let input = source.open(AVMediaType::AVMEDIA_TYPE_AUDIO, start)?;
        let decoder = open_decoder(&input)?;
        Ok(Self { input, decoder })
    }
}

fn open_decoder(input: &Input) -> Result<Decoder> {
    let mut decoder = CodecContext::from_parameters(input.parameters())?.decoder();
    decoder.set_packet_time_base(input.time_base());
    decoder.audio().context("opening the audio decoder")
}

struct Writer<'a> {
    clock: &'a Clock,
    epoch: u64,
    output: &'a mut Output,
    segment: Segment,
    time_base: Rational,
    recent: Recent,
    filters: Option<Filters>,
    // Nothing comes after what the filters have.
    has_ended: bool,
    filtered: AudioFrame,
}

struct Filters {
    // Owns both contexts.
    _graph: Graph,
    input: FilterContext,
    output: FilterContext,
}

#[derive(Clone, Copy)]
enum Piece {
    Filtered,
    Silence,
}

enum Step {
    Done,
    // What the filters give now is at another speed, and takes the place of everything that hasn't been played.
    SpeedChanged,
    // The job is over.
    Stopped,
}

impl Writer<'_> {
    // Returns false once this job is over.
    fn push(&mut self, frame: &mut AudioFrame) -> Result<bool> {
        let pts = frame.timestamp();
        frame.set_pts(pts);
        let (rate, is_live) = (self.output.rate(), self.clock.live.is_some());
        let filters = match &mut self.filters {
            Some(filters) => filters,
            none => none.insert(Filters::new(frame, self.time_base, &self.segment, rate, is_live)?),
        };
        filters.input.source().add(frame).context("filtering the audio")?;
        self.recent.keep(frame, self.segment.position(self.clock.control.read.load(Acquire)));
        self.drain()
    }

    fn flush(&mut self) -> Result<bool> {
        self.has_ended = true;
        if let Some(filters) = &mut self.filters {
            filters.input.source().flush().context("filtering the audio")?;
        }
        self.drain()
    }

    fn change_format(&mut self) {
        self.recent.clear();
        self.filters = None;
        self.has_ended = false;
    }

    fn follow_speed(&mut self) -> Result<bool> {
        let Some(segment) = self.clock.splice(self.epoch, self.output, self.recent.start()) else { return Ok(false) };
        self.segment = segment;
        let first = self.recent.first().context("no sound to go on with")?;
        let mut filters = Filters::new(first, self.time_base, &segment, self.output.rate(), self.clock.live.is_some())?;
        for frame in self.recent.iter() {
            filters.input.source().add(frame).context("filtering the audio")?;
        }
        if self.has_ended {
            filters.input.source().flush().context("filtering the audio")?;
        }
        self.filters = Some(filters);
        Ok(true)
    }

    // The video can be longer than the audio, so silence keeps the clock running until it ends.
    fn finish(&mut self) -> Result<()> {
        'sound: loop {
            let audio_end = self.output.written();
            let mut end = None;
            while end.is_none_or(|end| self.output.written() < end) {
                if end.is_none() {
                    end = self.clock.video_end().map(|position| {
                        let seconds = (position - self.segment.start).max(0.0) / self.segment.speed;
                        audio_end.max(self.segment.frame + (seconds * f64::from(self.output.rate())).ceil() as u64)
                    });
                    if let Some(end) = end {
                        self.clock.end_segment(self.epoch, end);
                        continue;
                    }
                }
                match self.write(Piece::Silence)? {
                    Step::Done if self.clock.is_current_audio(self.epoch) => {}
                    Step::SpeedChanged if self.drain()? => continue 'sound,
                    _ => return Ok(()),
                }
            }
            match self.wait_until_heard()? {
                Step::SpeedChanged if self.drain()? => {}
                _ => return Ok(()),
            }
        }
    }

    // Waits until everything so far has been played. False if the job is over before that.
    fn is_heard(&mut self) -> Result<bool> {
        loop {
            self.clock.end_before_gap(self.epoch, self.output.written());
            match self.wait_until_heard()? {
                Step::Done => return Ok(true),
                Step::SpeedChanged if self.drain()? => {}
                _ => return Ok(false),
            }
        }
    }

    fn wait_until_heard(&mut self) -> Result<Step> {
        while self.clock.is_current_audio(self.epoch) {
            if self.clock.control.has_ended() {
                return Ok(Step::Done);
            }
            if self.follow_speed()? {
                return Ok(Step::SpeedChanged);
            }
            self.rest();
        }
        Ok(Step::Stopped)
    }

    fn drain(&mut self) -> Result<bool> {
        while let Some(filters) = &mut self.filters
            && filters.output.sink().frame(&mut self.filtered).is_ok()
        {
            if let Step::Stopped = self.write(Piece::Filtered)? {
                return Ok(false);
            }
        }
        Ok(self.clock.is_current_audio(self.epoch))
    }

    fn write(&mut self, piece: Piece) -> Result<Step> {
        let mut written = 0;
        loop {
            if self.follow_speed()? {
                return Ok(Step::SpeedChanged);
            }
            let frames = match piece {
                Piece::Filtered => self.filtered.plane::<Frame>(0),
                Piece::Silence => &SILENCE,
            };
            written += self.output.write(&frames[written..]);
            if written == frames.len() {
                return Ok(Step::Done);
            }
            if !self.clock.is_current_audio(self.epoch) {
                return Ok(Step::Stopped);
            }
            self.rest();
        }
    }

    fn rest(&mut self) {
        let is_wanted = self.clock.wants_sound();
        if self.output.tend(is_wanted) {
            self.clock.restart_audio();
        } else {
            self.clock.wait(is_wanted, Duration::from_millis(if is_wanted { 20 } else { 250 }));
        }
    }
}

impl Filters {
    fn new(frame: &AudioFrame, time_base: Rational, segment: &Segment, rate: u32, is_live: bool) -> Result<Self> {
        let find = |name| filter::find(name).with_context(|| format!("FFmpeg has no {name} filter"));
        let mut graph = Graph::new();
        // SAFETY: the graph was just allocated, and its thread count is read when the first filter
        // is added. By default it starts a thread per processor core.
        unsafe { (*graph.as_mut_ptr()).nb_threads = 1 };
        let input = graph.add(
            &find("abuffer")?,
            "in",
            &format!(
                "time_base={}/{}:sample_rate={}:sample_fmt={}:channel_layout=0x{:x}",
                time_base.numerator(),
                time_base.denominator(),
                frame.rate(),
                frame.format().name(),
                frame.channel_layout().bits(),
            ),
        )?;
        let output = graph.add(&find("abuffersink")?, "out", "")?;

        let mut chain = format!("atrim=start={:.6}", segment.start);
        if is_live {
            // Fills short gaps. Otherwise the sound would run ahead of the picture, hour by hour.
            chain += ",aresample=async=1:min_hard_comp=0.05";
        }
        let mut speed = segment.speed;
        while speed < SLOWEST_ATEMPO {
            chain += &format!(",atempo={SLOWEST_ATEMPO}");
            speed /= SLOWEST_ATEMPO;
        }
        if (speed - 1.0).abs() > 0.001 {
            chain += &format!(",atempo={speed:.4}");
        }
        chain += &format!(",aresample={rate},aformat=sample_fmts=flt:channel_layouts=stereo");
        graph.output("in", 0)?.input("out", 0)?.parse(&chain)?;
        graph.validate().context("setting up the audio filters")?;
        Ok(Self { _graph: graph, input, output })
    }
}

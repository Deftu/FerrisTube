use std::mem::replace;
use std::sync::Arc;

use anyhow::{Context, Result, bail};
use ffmpeg_next::codec::Parameters;
use ffmpeg_next::ffi::AVMediaType;
use ffmpeg_next::{Packet, Rational};

use crate::demux::{Demuxer, Format, Read};
use crate::live::segment::{Segment, SegmentReader};
use crate::live::source::{SegmentSource, Target};

const TIME_BASE: Rational = Rational(1, 1_000_000);
// Silence fills shorter ones.
const SHORTEST_GAP: f64 = 0.5;
const MAX_DAMAGED: u32 = 5;
const MAX_LOOKS: u32 = 8;

// Reads one segment after the other, each with a demuxer of its own. One demuxer for all of them would
// remember every packet of a stream that may run for days.
pub struct SegmentInput {
    source: Arc<SegmentSource>,
    kind: AVMediaType,
    demuxer: Option<Demuxer>,
    format: Option<Format>,
    // The first packet of a segment, read to see when it starts.
    first: Option<Packet>,
    has_changed: bool,
    end: Option<f64>,
    // Opened for this place, and nothing has been read since.
    placed: Option<Option<f64>>,
}

impl SegmentInput {
    pub fn open(source: Arc<SegmentSource>, kind: AVMediaType, start: Option<f64>) -> Result<Self> {
        let mut input = Self {
            source,
            kind,
            demuxer: None,
            format: None,
            first: None,
            has_changed: false,
            end: None,
            placed: None,
        };
        input.go_to(start)?;
        if input.format.is_none() {
            bail!("the live stream is empty");
        }
        input.placed = Some(start);
        Ok(input)
    }

    pub fn parameters(&self) -> Parameters {
        self.format.as_ref().map_or_else(Parameters::new, Format::parameters)
    }

    pub fn time_base(&self) -> Rational {
        TIME_BASE
    }

    pub fn frame_rate(&self) -> f64 {
        self.format.as_ref().map_or(0.0, |format| format.frame_rate)
    }

    pub fn seek(&mut self, seconds: f64) -> Result<()> {
        if self.placed.take() != Some(Some(seconds)) {
            self.go_to(Some(seconds))?;
        }
        Ok(())
    }

    // Returns where the first segment there starts.
    pub fn seek_to_edge(&mut self) -> Result<f64> {
        if self.placed.take() != Some(None) {
            self.go_to(None)?;
        }
        self.start().context("the live stream is empty")
    }

    fn go_to(&mut self, position: Option<f64>) -> Result<()> {
        self.leave();
        self.end = None;
        let Some(position) = position else {
            self.source.seek(Target::Edge);
            self.advance()?;
            return Ok(());
        };
        self.source.seek(Target::Position(position));
        let timeline = self.source.timeline().clone();
        let pace = timeline.segment();
        // Known to start before the position, and after it.
        let (mut before, mut after) = (None, None);
        for _ in 0..MAX_LOOKS {
            let Some((number, start)) = self.advance()? else { break };
            let is_after = position < start - 0.05;
            let is_long_before = position >= start + 1.25 * pace;
            let next = if is_after {
                after = Some(number);
                let step = ((start - position) / pace).ceil().max(1.0) as u64;
                let least = before.map_or(timeline.first(), |before| before + 1);
                number.saturating_sub(step).max(least)
            } else if is_long_before {
                before = Some(number);
                let step = ((position - start) / pace).max(1.0) as u64;
                let most = after.map_or(timeline.head().unwrap_or(number), |after: u64| after - 1);
                (number + step).min(most)
            } else {
                break;
            };
            if (is_after && next >= number) || (is_long_before && next <= number) {
                break;
            }
            self.leave();
            self.source.seek(Target::Number(next));
        }
        self.end = None;
        Ok(())
    }

    pub fn read(&mut self, packet: &mut Packet) -> Result<Read> {
        self.placed = None;
        loop {
            if replace(&mut self.has_changed, false) {
                return Ok(Read::Changed);
            }
            if let Some(first) = self.first.take() {
                let start = seconds(&first);
                if self.kind == AVMediaType::AVMEDIA_TYPE_AUDIO
                    && let Some((start, end)) = start.zip(self.end)
                    && start - end > SHORTEST_GAP
                {
                    return Ok(Read::Gap(start));
                }
                *packet = first;
                self.note_end(packet);
                return Ok(Read::Packet);
            }
            let Some(demuxer) = &mut self.demuxer else {
                match self.advance() {
                    Ok(Some(_)) => continue,
                    Ok(None) => return Ok(Read::End),
                    Err(_) if self.source.is_interrupted() => return Ok(Read::Interrupted),
                    Err(error) => return Err(error),
                }
            };
            match demuxer.read(packet) {
                Ok(Read::Packet) => {
                    packet.rescale_ts(demuxer.time_base(), TIME_BASE);
                    self.note_end(packet);
                    return Ok(Read::Packet);
                }
                Ok(_) => self.demuxer = None,
                Err(error) => {
                    log::warn!("a live segment ends too early: {error:#}");
                    self.demuxer = None;
                }
            }
        }
    }

    // Opens the next segment, and returns its number and where it starts.
    fn advance(&mut self) -> Result<Option<(u64, f64)>> {
        self.leave();
        let mut damaged = 0;
        loop {
            let Some(segment) = self.source.next()? else { return Ok(None) };
            let number = segment.number;
            match self.enter(segment) {
                Ok(start) => {
                    self.source.timeline().note_segment(number, start);
                    return Ok(Some((number, start)));
                }
                Err(error) => {
                    damaged += 1;
                    if damaged == MAX_DAMAGED {
                        return Err(error);
                    }
                    log::warn!("skipping a damaged live segment: {error:#}");
                    self.leave();
                }
            }
        }
    }

    fn enter(&mut self, segment: Arc<Segment>) -> Result<f64> {
        let reader = Arc::new(SegmentReader::new(segment));
        let mut demuxer = Demuxer::open_with(reader, self.kind, self.format.as_ref())?;
        let format = demuxer.format();
        let mut first = Packet::empty();
        if !matches!(demuxer.read(&mut first)?, Read::Packet) {
            bail!("the segment is empty");
        }
        first.rescale_ts(demuxer.time_base(), TIME_BASE);
        let start = seconds(&first).context("the segment doesn't say when it starts")?;
        match &self.format {
            Some(known) if known.is_like(&format) => {}
            known => {
                self.has_changed |= known.is_some();
                self.format = Some(format);
            }
        }
        (self.demuxer, self.first) = (Some(demuxer), Some(first));
        Ok(start)
    }

    fn leave(&mut self) {
        (self.demuxer, self.first) = (None, None);
    }

    fn start(&self) -> Option<f64> {
        seconds(self.first.as_ref()?)
    }

    fn note_end(&mut self, packet: &Packet) {
        let length = packet.duration().max(0) as f64 * f64::from(TIME_BASE);
        if let Some(start) = seconds(packet) {
            self.end = Some(self.end.map_or(start + length, |end| end.max(start + length)));
        }
    }
}

fn seconds(packet: &Packet) -> Option<f64> {
    Some(packet.pts().or_else(|| packet.dts())? as f64 * f64::from(TIME_BASE))
}

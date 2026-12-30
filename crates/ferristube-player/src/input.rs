use anyhow::Result;
use ffmpeg_next::codec::Parameters;
use ffmpeg_next::{Packet, Rational};

use crate::demux::{Demuxer, Read};
use crate::live::SegmentInput;

// The packets of one track.
pub enum Input {
    Whole(Demuxer),
    Live(Box<SegmentInput>),
}

impl Input {
    pub fn parameters(&self) -> Parameters {
        match self {
            Self::Whole(demuxer) => demuxer.parameters(),
            Self::Live(input) => input.parameters(),
        }
    }

    pub fn time_base(&self) -> Rational {
        match self {
            Self::Whole(demuxer) => demuxer.time_base(),
            Self::Live(input) => input.time_base(),
        }
    }

    // Of a live stream it's 0.
    pub fn duration(&self) -> f64 {
        match self {
            Self::Whole(demuxer) => demuxer.duration(),
            Self::Live(_) => 0.0,
        }
    }

    pub fn frame_rate(&self) -> f64 {
        match self {
            Self::Whole(demuxer) => demuxer.frame_rate(),
            Self::Live(input) => input.frame_rate(),
        }
    }

    pub fn is_live(&self) -> bool {
        matches!(self, Self::Live(_))
    }

    pub fn read(&mut self, packet: &mut Packet) -> Result<Read> {
        match self {
            Self::Whole(demuxer) => demuxer.read(packet),
            Self::Live(input) => input.read(packet),
        }
    }

    // Returns where that is.
    pub fn seek_to_edge(&mut self) -> Result<f64> {
        match self {
            Self::Whole(demuxer) => demuxer.seek(0.0).map(|()| 0.0),
            Self::Live(input) => input.seek_to_edge(),
        }
    }

    pub fn seek(&mut self, seconds: f64) -> Result<()> {
        match self {
            Self::Whole(demuxer) => demuxer.seek(seconds),
            Self::Live(input) => input.seek(seconds),
        }
    }
}

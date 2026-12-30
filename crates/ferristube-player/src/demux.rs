use std::ffi::{c_int, c_void};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::ptr;
use std::sync::Arc;

use anyhow::{Context, Result, bail, ensure};
use ffmpeg_next::codec::Parameters;
use ffmpeg_next::ffi::{
    AV_TIME_BASE, AVCodecID, AVERROR, AVERROR_EOF, AVERROR_EXIT, AVERROR_EXTERNAL, AVFMT_FLAG_CUSTOM_IO,
    AVFormatContext, AVIOContext, AVMediaType, AVSEEK_FLAG_BACKWARD, AVSEEK_SIZE, EIO, av_find_best_stream, av_free,
    av_freep, av_malloc, av_read_frame, av_rescale_q, avcodec_parameters_copy, avformat_alloc_context,
    avformat_close_input, avformat_find_stream_info, avformat_open_input, avformat_seek_file, avio_alloc_context,
    avio_context_free,
};
use ffmpeg_next::packet::Mut;
use ffmpeg_next::{Error, Packet, Rational};

const IO_BUFFER: usize = 64 << 10;

pub enum Read {
    Packet,
    // What comes next needs another decoder.
    Changed,
    // Nothing up to this position is there. Only for sound.
    Gap(f64),
    End,
    Interrupted,
}

// What a demuxer reads. FFmpeg calls it from C, one call at a time.
pub trait Bytes: Send + Sync {
    fn read(&self, out: &mut [u8]) -> Result<usize>;
    fn seek(&self, position: u64);
    fn position(&self) -> u64;
    fn size(&self) -> Result<u64>;
    // The bitrate follows from this, and with it how much to keep ready.
    fn set_duration(&self, seconds: f64);
    fn is_interrupted(&self) -> bool;
    fn failure(&self) -> Option<String>;
}

// What a decoder has to know about a track.
pub struct Format {
    header: Header,
    parameters: Parameters,
    pub frame_rate: f64,
}

#[derive(Clone, Default, PartialEq)]
struct Header {
    codec: Option<AVCodecID>,
    width: c_int,
    height: c_int,
    rate: c_int,
    channels: c_int,
    data: Vec<u8>,
}

impl Format {
    pub fn is_like(&self, other: &Self) -> bool {
        self.header == other.header
    }

    pub fn parameters(&self) -> Parameters {
        self.parameters.clone()
    }
}

pub struct Demuxer {
    context: *mut AVFormatContext,
    io: *mut AVIOContext,
    // In a box, because C only takes thin pointers.
    source: Box<Arc<dyn Bytes>>,
    stream: c_int,
    header: Header,
    time_base: Rational,
}

// SAFETY: FFmpeg contexts have no thread affinity, and `&mut self` keeps use exclusive.
unsafe impl Send for Demuxer {}

impl Demuxer {
    pub fn open(source: Arc<dyn Bytes>, kind: AVMediaType) -> Result<Self> {
        Self::open_with(source, kind, None)
    }

    // Skips a slow look into the stream if its header says the same as `known`.
    pub fn open_with(source: Arc<dyn Bytes>, kind: AVMediaType, known: Option<&Format>) -> Result<Self> {
        let source = Box::new(source);
        source.seek(0);
        // SAFETY: pointers are checked before use, and `demuxer` frees both contexts on early returns.
        unsafe {
            let buffer = av_malloc(IO_BUFFER);
            ensure!(!buffer.is_null(), "out of memory");
            let io = avio_alloc_context(
                buffer.cast(),
                IO_BUFFER as c_int,
                0,
                ptr::from_ref(&*source).cast_mut().cast(),
                Some(read),
                None,
                Some(seek),
            );
            if io.is_null() {
                av_free(buffer);
                bail!("out of memory");
            }
            let mut demuxer = Self {
                context: avformat_alloc_context(),
                io,
                source,
                stream: 0,
                header: Header::default(),
                time_base: Rational(1, 1),
            };
            ensure!(!demuxer.context.is_null(), "out of memory");
            (*demuxer.context).pb = io;
            (*demuxer.context).flags |= AVFMT_FLAG_CUSTOM_IO as c_int;

            // On failure this frees the context and clears the pointer.
            let code = avformat_open_input(&mut demuxer.context, ptr::null(), ptr::null(), ptr::null_mut());
            demuxer.check(code).context("opening the stream")?;
            // Some containers only show their tracks once their data has been read.
            let header = demuxer.find_track(kind).ok().map(|()| demuxer.read_header());
            let is_known = known.zip(header.as_ref()).is_some_and(|(known, header)| known.header == *header);
            if !is_known {
                let code = avformat_find_stream_info(demuxer.context, ptr::null_mut());
                demuxer.check(code).context("reading the stream's header")?;
                demuxer.find_track(kind).context("no usable track")?;
            }
            demuxer.header = header.unwrap_or_else(|| demuxer.read_header());
            demuxer.time_base = (*demuxer.stream_ptr()).time_base.into();
            demuxer.source.set_duration(demuxer.duration());
            Ok(demuxer)
        }
    }

    fn find_track(&mut self, kind: AVMediaType) -> Result<()> {
        // SAFETY: the context is open.
        self.stream = check(unsafe { av_find_best_stream(self.context, kind, -1, -1, ptr::null_mut(), 0) })?;
        Ok(())
    }

    fn read_header(&self) -> Header {
        // SAFETY: the stream index came from FFmpeg, and `extradata` has `extradata_size` bytes if it's not null.
        unsafe {
            let parameters = &*(*self.stream_ptr()).codecpar;
            let size = parameters.extradata_size.max(0) as usize;
            let data = if parameters.extradata.is_null() || size == 0 {
                Vec::new()
            } else {
                std::slice::from_raw_parts(parameters.extradata, size).to_vec()
            };
            Header {
                codec: Some(parameters.codec_id),
                width: parameters.width,
                height: parameters.height,
                rate: parameters.sample_rate,
                channels: parameters.ch_layout.nb_channels,
                data,
            }
        }
    }

    pub fn format(&self) -> Format {
        Format { header: self.header.clone(), parameters: self.parameters(), frame_rate: self.frame_rate() }
    }

    // SAFETY: callers need `stream` to be an index FFmpeg returned for this context.
    unsafe fn stream_ptr(&self) -> *mut ffmpeg_next::ffi::AVStream {
        // SAFETY: upheld by the caller.
        unsafe { *(*self.context).streams.add(self.stream as usize) }
    }

    pub fn parameters(&self) -> Parameters {
        let mut parameters = Parameters::new();
        // SAFETY: both sides are valid, and the copy owns its data.
        unsafe { avcodec_parameters_copy(parameters.as_mut_ptr(), (*self.stream_ptr()).codecpar) };
        parameters
    }

    pub fn time_base(&self) -> Rational {
        self.time_base
    }

    pub fn duration(&self) -> f64 {
        // SAFETY: the context is open.
        let duration = unsafe { (*self.context).duration };
        duration.max(0) as f64 / f64::from(AV_TIME_BASE)
    }

    pub fn frame_rate(&self) -> f64 {
        // SAFETY: the stream index came from FFmpeg.
        let rate = Rational::from(unsafe { (*self.stream_ptr()).avg_frame_rate });
        if rate.denominator() == 0 { 0.0 } else { f64::from(rate) }
    }

    pub fn read(&mut self, packet: &mut Packet) -> Result<Read> {
        loop {
            // SAFETY: the context is open. `av_read_frame` would leak the packet's old data.
            let code = unsafe {
                ffmpeg_next::ffi::av_packet_unref(packet.as_mut_ptr());
                av_read_frame(self.context, packet.as_mut_ptr())
            };
            // An interrupted read can still return the part of a packet it got.
            if self.source.is_interrupted() {
                return Ok(Read::Interrupted);
            }
            // The WebM reader takes a failed download for the end of the file.
            if let Some(error) = self.source.failure() {
                bail!("reading the stream: {error}");
            }
            if code == AVERROR_EOF {
                return Ok(Read::End);
            }
            check(code).context("reading the stream")?;
            if packet.stream() == self.stream as usize {
                return Ok(Read::Packet);
            }
        }
    }

    pub fn seek(&mut self, seconds: f64) -> Result<()> {
        let microseconds = (seconds.max(0.0) * f64::from(AV_TIME_BASE)) as i64;
        // SAFETY: the context is open, and `pb` is `self.io`. An interrupted read leaves its
        // error there, which would fail every later read.
        unsafe {
            (*self.io).error = 0;
            (*self.io).eof_reached = 0;
            let target = av_rescale_q(microseconds, Rational(1, AV_TIME_BASE).into(), self.time_base.into());
            let code =
                avformat_seek_file(self.context, self.stream, i64::MIN, target, target, AVSEEK_FLAG_BACKWARD as c_int);
            self.check(code).context("seeking")?;
        }
        Ok(())
    }

    // FFmpeg only knows that a read failed. The source knows why.
    fn check(&self, code: c_int) -> Result<c_int> {
        match self.source.failure() {
            Some(error) if code < 0 => bail!(error),
            _ => check(code),
        }
    }
}

impl Drop for Demuxer {
    fn drop(&mut self) {
        // SAFETY: closing accepts null and leaves custom IO alone. FFmpeg may have replaced the
        // IO buffer, so the current one is freed.
        unsafe {
            avformat_close_input(&mut self.context);
            av_freep(ptr::addr_of_mut!((*self.io).buffer).cast());
            avio_context_free(&mut self.io);
        }
    }
}

fn check(code: c_int) -> Result<c_int> {
    if code < 0 { Err(Error::from(code).into()) } else { Ok(code) }
}

unsafe extern "C" fn read(opaque: *mut c_void, buffer: *mut u8, size: c_int) -> c_int {
    // SAFETY: the demuxer keeps the source alive, and `buffer` has `size` writable bytes.
    let (source, out) =
        unsafe { (&*opaque.cast::<Arc<dyn Bytes>>(), std::slice::from_raw_parts_mut(buffer, size.max(0) as usize)) };
    match catch_unwind(AssertUnwindSafe(|| source.read(out))) {
        Ok(Ok(0)) => AVERROR_EOF,
        Ok(Ok(count)) => count as c_int,
        Ok(Err(error)) => {
            log::debug!("stream read ended: {error:#}");
            if source.is_interrupted() { AVERROR_EXIT } else { AVERROR(EIO) }
        }
        Err(_) => AVERROR_EXTERNAL,
    }
}

unsafe extern "C" fn seek(opaque: *mut c_void, offset: i64, whence: c_int) -> i64 {
    const SET: c_int = 0;
    const CURRENT: c_int = 1;
    const END: c_int = 2;
    // SAFETY: as in `read`.
    let source = unsafe { &*opaque.cast::<Arc<dyn Bytes>>() };
    let result = catch_unwind(AssertUnwindSafe(|| {
        if whence & AVSEEK_SIZE as c_int != 0 {
            return source.size().map(|size| size as i64);
        }
        let base = match whence & 3 {
            SET => 0,
            CURRENT => source.position() as i64,
            END => source.size()? as i64,
            _ => bail!("unknown seek origin"),
        };
        let position = base.checked_add(offset).filter(|&position| position >= 0).context("seek out of range")?;
        source.seek(position as u64);
        Ok(position)
    }));
    match result {
        Ok(Ok(position)) => position,
        Ok(Err(_)) => i64::from(if source.is_interrupted() { AVERROR_EXIT } else { AVERROR(EIO) }),
        Err(_) => i64::from(AVERROR_EXTERNAL),
    }
}

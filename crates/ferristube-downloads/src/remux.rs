use std::fs;
use std::path::Path;
use std::slice::Iter;

use anyhow::{Context, Error as AnyError, Result, ensure};
use base64::Engine;
use base64::prelude::BASE64_STANDARD;
use ffmpeg_next::codec::packet::Flags;
use ffmpeg_next::codec::{Id, Parameters};
use ffmpeg_next::error::ENOSPC;
use ffmpeg_next::ffi::{AV_DISPOSITION_ATTACHED_PIC, AV_DISPOSITION_DEFAULT, AV_INPUT_BUFFER_PADDING_SIZE, av_mallocz};
use ffmpeg_next::format::context::{Input, Output};
use ffmpeg_next::format::{input, output_as};
use ffmpeg_next::media::Type;
use ffmpeg_next::{Dictionary, Error, Packet, Rational, init};
use isolang::Language;
use log::Level;

use crate::captions::Subtitle;
use crate::export::ExportProgress;
use crate::info::Chapter;
use crate::linked_text::video_address;
use crate::manifest::CaptionInfo;
use crate::problem::{Problem, ProblemKind};
use crate::saved::Saved;

const MILLISECONDS: Rational = Rational(1, 1000);
// The look that MP4 subtitles must come with: white 18 point text at the bottom center.
const MP4_SUBTITLE_STYLE: &[u8] = &[
    0, 0, 0, 0, 1, 0xff, 0, 0, 0, 0, // flags, alignment, background
    0, 0, 0, 0, 0, 0, 0, 0, // box
    0, 0, 0, 0, 0, 1, 0, 18, 0xff, 0xff, 0xff, 0xff, // font 1
    0, 0, 0, 18, b'f', b't', b'a', b'b', 0, 1, 0, 1, 5, b'S', b'e', b'r', b'i', b'f',
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    Mp4,
    Matroska,
    M4a,
    Opus,
}

pub struct SubtitleTrack<'a> {
    pub info: &'a CaptionInfo,
    pub subtitles: Vec<Subtitle>,
}

pub struct Remux<'a> {
    pub format: Format,
    pub video: Option<&'a Path>,
    pub audio: &'a Path,
    pub thumbnail: Option<&'a Path>,
    pub subtitles: Vec<SubtitleTrack<'a>>,
    // For the title and so on.
    pub saved: &'a Saved,
}

struct Picture {
    bytes: Vec<u8>,
    parameters: Parameters,
    is_png: bool,
    width: u32,
    height: u32,
}

// Something that still has packets for the file.
struct Feed<'a> {
    source: Source<'a>,
    stream: usize,
    time_base: Rational,
    next: Option<Packet>,
}

enum Source<'a> {
    File { input: Input, stream: usize },
    Subtitles { left: Iter<'a, Subtitle>, is_mp4: bool },
}

impl Remux<'_> {
    pub fn write(&self, target: &Path, progress: &ExportProgress) -> Result<(), Problem> {
        self.copy(target, progress).map_err(|error| {
            if let Some(problem) = error.downcast_ref::<Problem>() {
                return problem.clone();
            }
            self.saved.id.note(Level::Warn, format_args!("exporting it: {error:#}"));
            match error.downcast_ref::<Error>() {
                Some(Error::Other { errno: ENOSPC }) => {
                    Problem::new(ProblemKind::DiskFull, "The drive is full. Free up some space and try again.")
                }
                _ => Problem::new(ProblemKind::Export, "Couldn't save this video as a file."),
            }
        })
    }

    fn copy(&self, target: &Path, progress: &ExportProgress) -> Result<()> {
        init()?;
        let is_mp4 = matches!(self.format, Format::Mp4 | Format::M4a);
        let muxer = match self.format {
            Format::Mp4 => "mp4",
            Format::Matroska => "matroska",
            Format::M4a => "ipod",
            Format::Opus => "opus",
        };
        ensure!(target.to_str().is_some_and(|path| !path.contains('\0')), "FFmpeg can't read this path");
        let mut output = output_as(target, muxer).context("creating the file")?;
        self.describe(&mut output)?;

        let mut feeds = Vec::new();
        if let Some(video) = self.video {
            feeds.push(add_file(&mut output, video, Type::Video, &[])?);
        }
        let picture = self.thumbnail.and_then(|path| {
            read_picture(path).inspect_err(|error| log::warn!("exporting without a picture: {error:#}")).ok()
        });
        let mut audio_tags = self.audio_tags();
        if self.format == Format::Opus {
            audio_tags.extend(self.tags());
            audio_tags.extend(picture.as_ref().map(|picture| ("METADATA_BLOCK_PICTURE", picture.for_opus())));
        }
        feeds.push(add_file(&mut output, self.audio, Type::Audio, &audio_tags)?);
        for track in &self.subtitles {
            feeds.push(add_subtitles(&mut output, track, is_mp4)?);
        }
        let cover = match &picture {
            Some(picture) if is_mp4 => Some(add_cover(&mut output, picture)?),
            Some(picture) if self.format == Format::Matroska => {
                attach(&mut output, picture)?;
                None
            }
            _ => None,
        };

        output.write_header().context("writing the header")?;
        if let (Some(stream), Some(picture)) = (cover, &picture) {
            let mut packet = Packet::copy(&picture.bytes);
            packet.set_stream(stream);
            packet.set_flags(Flags::KEY);
            packet.set_pts(Some(0));
            packet.set_dts(Some(0));
            packet.write_interleaved(&mut output).context("writing the picture")?;
        }
        // The header changes the units that streams count time in.
        let units: Vec<_> = output.streams().map(|stream| stream.time_base()).collect();
        for feed in &mut feeds {
            feed.advance()?;
        }
        let duration = self.saved.duration.max(0.001);
        while let Some(feed) = earliest(&mut feeds) {
            if progress.is_cancelled() {
                return Err(Problem::new(ProblemKind::Cancelled, "Cancelled.").into());
            }
            let time = feed.time();
            let Some(mut packet) = feed.next.take() else { break };
            feed.advance()?;
            packet.rescale_ts(feed.time_base, units.get(feed.stream).copied().context("a stream went missing")?);
            packet.set_stream(feed.stream);
            packet.set_position(-1);
            packet.write_interleaved(&mut output).context("writing the file")?;
            progress.report(time / duration);
        }
        output.write_trailer().context("finishing the file")?;
        progress.report(1.0);
        Ok(())
    }

    fn describe(&self, output: &mut Output) -> Result<()> {
        output.set_metadata(dictionary(&self.tags()));
        let duration = (self.saved.duration * 1000.0) as i64;
        // FFmpeg writes 45.5 seconds as 46.5 into an Opus file, and only gets whole ones right.
        let step = if self.format == Format::Opus { 1000 } else { 1 };
        let start = |chapter: &Chapter| (chapter.start.max(0.0) * 1000.0) as i64 / step * step;
        let mut chapters: Vec<_> = self.saved.info.chapters.iter().map(|chapter| (start(chapter), chapter)).collect();
        chapters.sort_by_key(|(start, _)| *start);
        chapters.dedup_by_key(|(start, _)| *start);
        chapters.retain(|(start, _)| *start < duration);
        let ends: Vec<_> = chapters.iter().skip(1).map(|(start, _)| *start).chain([duration]).collect();
        for (number, ((start, chapter), end)) in chapters.into_iter().zip(ends).enumerate() {
            output.add_chapter(number as i64 + 1, MILLISECONDS, start, end, clean(&chapter.title))?;
        }
        Ok(())
    }

    fn tags(&self) -> Vec<(&'static str, String)> {
        let (saved, info) = (self.saved, &self.saved.info);
        // Players only read a date in this form.
        let date = info.published.map(|day| day.to_string());
        let tags = [
            ("title", saved.title.clone()),
            ("artist", saved.channel.clone()),
            ("album_artist", saved.channel.clone()),
            ("description", info.description.text.clone()),
            ("synopsis", info.description.text.clone()),
            ("date", date.unwrap_or_default()),
            ("genre", info.category.clone().unwrap_or_default()),
            ("keywords", info.keywords.join(", ")),
            // The comment of an Ogg file is its description, and this is where players look for the address instead.
            (if self.format == Format::Opus { "PURL" } else { "comment" }, video_address(saved.id.as_str())),
        ];
        let is_wanted = |name: &str| name != "synopsis" || matches!(self.format, Format::Mp4 | Format::M4a);
        tags.into_iter().filter(|(name, value)| !value.is_empty() && is_wanted(name)).collect()
    }

    fn audio_tags(&self) -> Vec<(&'static str, String)> {
        let track = self.saved.audio_track.as_ref();
        let language = track.and_then(|track| track.language.as_deref());
        track_tags(language, track.and_then(|track| track.name.as_deref()))
    }
}

fn track_tags(language: Option<&str>, name: Option<&str>) -> Vec<(&'static str, String)> {
    let language = language.and_then(three_letters).map(|language| ("language", language.to_owned()));
    // MP4 files have the name in the second one.
    let names = name.into_iter().flat_map(|name| [("title", name.to_owned()), ("handler_name", name.to_owned())]);
    language.into_iter().chain(names).collect()
}

// Turns "en-US" into "eng", which both containers want.
fn three_letters(language: &str) -> Option<&'static str> {
    let code = match language.split(['-', '_']).next()? {
        // YouTube still has the old codes of Hebrew, Indonesian and Yiddish.
        "iw" => "he",
        "in" => "id",
        "ji" => "yi",
        code => code,
    };
    Some(Language::from_639_1(code).or_else(|| Language::from_639_3(code))?.to_639_3())
}

fn dictionary(tags: &[(&str, String)]) -> Dictionary<'static> {
    let mut dictionary = Dictionary::new();
    tags.iter().for_each(|(name, value)| dictionary.set(name, &clean(value)));
    dictionary
}

// The bindings panic on a text with a zero in it.
fn clean(text: &str) -> String {
    text.replace('\0', "")
}

fn add_file(output: &mut Output, path: &Path, kind: Type, tags: &[(&'static str, String)]) -> Result<Feed<'static>> {
    ensure!(path.to_str().is_some_and(|path| !path.contains('\0')), "FFmpeg can't read this path");
    let input = input(path).context("opening the saved file")?;
    let from = input.streams().best(kind).context("the saved file has nothing to play")?;
    let (index, time_base) = (from.index(), from.time_base());
    let mut to = output.add_stream(Id::None)?;
    to.set_parameters(from.parameters());
    to.set_time_base(time_base);
    to.set_avg_frame_rate(from.avg_frame_rate());
    to.set_metadata(dictionary(tags));
    let stream = to.index();
    // SAFETY: the stream was just made and has its parameters. The old container's tag may mean nothing in the new one.
    unsafe {
        let to = to.as_mut_ptr();
        (*(*to).codecpar).codec_tag = 0;
        (*to).disposition = AV_DISPOSITION_DEFAULT as _;
    }
    Ok(Feed { source: Source::File { input, stream: index }, stream, time_base, next: None })
}

fn add_subtitles<'a>(output: &mut Output, track: &'a SubtitleTrack<'_>, is_mp4: bool) -> Result<Feed<'a>> {
    let mut parameters = Parameters::new();
    parameters.set_medium(Type::Subtitle);
    parameters.set_id(if is_mp4 { Id::MOV_TEXT } else { Id::SUBRIP });
    if is_mp4 {
        set_extra_data(&mut parameters, MP4_SUBTITLE_STYLE)?;
    }
    let mut stream = output.add_stream(Id::None)?;
    stream.set_parameters(parameters);
    stream.set_time_base(MILLISECONDS);
    stream.set_metadata(dictionary(&track_tags(Some(&track.info.language), Some(&track.info.name))));
    let source = Source::Subtitles { left: track.subtitles.iter(), is_mp4 };
    Ok(Feed { source, stream: stream.index(), time_base: MILLISECONDS, next: None })
}

fn add_cover(output: &mut Output, picture: &Picture) -> Result<usize> {
    let mut stream = output.add_stream(Id::None)?;
    stream.set_parameters(picture.parameters.clone());
    // SAFETY: the stream was just made and has its parameters.
    unsafe {
        let stream = stream.as_mut_ptr();
        (*(*stream).codecpar).codec_tag = 0;
        (*stream).disposition = AV_DISPOSITION_ATTACHED_PIC as _;
    }
    Ok(stream.index())
}

// Matroska has files next to its tracks, and players look for one with this name.
fn attach(output: &mut Output, picture: &Picture) -> Result<()> {
    let mut parameters = Parameters::new();
    parameters.set_medium(Type::Attachment);
    parameters.set_id(picture.parameters.id());
    set_extra_data(&mut parameters, &picture.bytes)?;
    let mut stream = output.add_stream(Id::None)?;
    stream.set_parameters(parameters);
    let name = if picture.is_png { "cover.png" } else { "cover.jpg" };
    stream.set_metadata(dictionary(&[("filename", name.to_owned()), ("mimetype", picture.mime().to_owned())]));
    Ok(())
}

fn set_extra_data(parameters: &mut Parameters, data: &[u8]) -> Result<()> {
    let size = i32::try_from(data.len()).context("too much extra data")?;
    // SAFETY: the parameters are new, so no older data leaks. They free the block, which is as long
    // as FFmpeg asks for.
    unsafe {
        let block = av_mallocz(data.len() + AV_INPUT_BUFFER_PADDING_SIZE as usize).cast::<u8>();
        ensure!(!block.is_null(), "out of memory");
        block.copy_from_nonoverlapping(data.as_ptr(), data.len());
        let parameters = parameters.as_mut_ptr();
        (*parameters).extradata = block;
        (*parameters).extradata_size = size;
    }
    Ok(())
}

fn read_picture(path: &Path) -> Result<Picture> {
    let bytes = fs::read(path)?;
    ensure!(path.to_str().is_some(), "FFmpeg can't read this path");
    let input = input(path)?;
    let parameters = input.streams().best(Type::Video).context("no picture in the file")?.parameters();
    let is_png = parameters.id() == Id::PNG;
    ensure!(is_png || parameters.id() == Id::MJPEG, "the picture is neither JPEG nor PNG");
    // SAFETY: the parameters are valid for as long as the variable.
    let (width, height) = unsafe { ((*parameters.as_ptr()).width, (*parameters.as_ptr()).height) };
    ensure!(width > 0 && height > 0, "the picture is damaged");
    Ok(Picture { bytes, parameters, is_png, width: width as u32, height: height as u32 })
}

impl Picture {
    fn mime(&self) -> &'static str {
        if self.is_png { "image/png" } else { "image/jpeg" }
    }

    // Ogg has no place for pictures, so players read them from a comment laid out like FLAC's.
    fn for_opus(&self) -> String {
        const FRONT_COVER: u32 = 3;
        const BITS_PER_PIXEL: u32 = 24;
        let mime = self.mime();
        let mut block = Vec::with_capacity(self.bytes.len() + 64);
        let number = |block: &mut Vec<u8>, number: u32| block.extend_from_slice(&number.to_be_bytes());
        number(&mut block, FRONT_COVER);
        number(&mut block, mime.len() as u32);
        block.extend_from_slice(mime.as_bytes());
        let (no_description, no_palette) = (0, 0);
        for value in [no_description, self.width, self.height, BITS_PER_PIXEL, no_palette, self.bytes.len() as u32] {
            number(&mut block, value);
        }
        block.extend_from_slice(&self.bytes);
        BASE64_STANDARD.encode(block)
    }
}

fn earliest<'a, 'b>(feeds: &'b mut [Feed<'a>]) -> Option<&'b mut Feed<'a>> {
    feeds.iter_mut().filter(|feed| feed.next.is_some()).min_by(|a, b| a.time().total_cmp(&b.time()))
}

impl Feed<'_> {
    // In seconds.
    fn time(&self) -> f64 {
        let packet = self.next.as_ref();
        packet.and_then(|packet| packet.dts().or(packet.pts())).unwrap_or(0) as f64 * f64::from(self.time_base)
    }

    fn advance(&mut self) -> Result<()> {
        self.next = match &mut self.source {
            Source::File { input, stream } => loop {
                let mut packet = Packet::empty();
                match packet.read(input) {
                    Ok(()) if packet.stream() == *stream && packet.size() > 0 => break Some(packet),
                    Ok(()) => {}
                    Err(Error::Eof) => break None,
                    Err(error) => return Err(AnyError::from(error).context("reading the saved file")),
                }
            },
            Source::Subtitles { left, is_mp4 } => left.next().map(|subtitle| subtitle.packet(*is_mp4)),
        };
        Ok(())
    }
}

impl Subtitle {
    fn packet(&self, is_mp4: bool) -> Packet {
        let mut data = Vec::with_capacity(self.text.len() + 2);
        if is_mp4 {
            // MP4 puts the length in front, in two bytes.
            let mut length = self.text.len().min(usize::from(u16::MAX));
            while !self.text.is_char_boundary(length) {
                length -= 1;
            }
            data.extend_from_slice(&(length as u16).to_be_bytes());
            data.extend_from_slice(&self.text.as_bytes()[..length]);
        } else {
            data.extend_from_slice(self.text.as_bytes());
        }
        let mut packet = Packet::copy(&data);
        packet.set_pts(Some(self.start));
        packet.set_dts(Some(self.start));
        packet.set_duration(self.end - self.start);
        packet.set_flags(Flags::KEY);
        packet
    }
}

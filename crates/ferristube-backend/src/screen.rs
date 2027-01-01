use std::sync::Arc;
use std::time::{Duration, Instant as StdInstant};

use anyhow::{Context, Result};
use ferristube_gpui_sys::{Picture, PictureSource, SYSTEM, Seen};
use ferristube_innertube::{AudioFormat, Av1, BreakPlace, Player, ShortLink, Stream, VideoFormat, YouTube};
use ferristube_log::Video;
use ferristube_player::{LiveTiming, LiveTrack, LiveTracks, Location, Options, Playback, SphereFormat, Tracks, View};
use parking_lot::Mutex;
use tokio::time::Instant;

use crate::audio_wish::AudioWish;
use crate::backend::Backend;
use crate::hdr::{Hdr, keep_playable};
use crate::live_source::{LiveSource, Track, timing};
use crate::quality::Rows;

pub struct Screen {
    pub playback: Playback,
    // The video that starts after this ad.
    pub next: Option<Arc<Self>>,
    // Where the person looks, if the video goes all around them.
    view: Mutex<View>,
}

// The field is the website's.
const FRONT: View = View { yaw: 0.0, pitch: 0.0, field: 100.0 };

impl Screen {
    pub fn new(playback: Playback, next: Option<Arc<Self>>) -> Self {
        Self { playback, next, view: Mutex::new(FRONT) }
    }

    pub fn view(&self) -> View {
        *self.view.lock()
    }

    // The next frame shows it, without laying out the window again.
    pub fn change_view(&self, change: impl FnOnce(&mut View)) {
        change(&mut self.view.lock());
    }

    pub fn set_video(&self, track: Track) -> Result<()> {
        match track {
            Track::Whole(location, sphere) => self.playback.set_video(location, sphere),
            Track::Live(track) => self.playback.set_live_video(track),
        }
    }
}

impl PictureSource for Screen {
    fn picture(&self, adapter: i64) -> Option<Picture> {
        if let Some(next) = &self.next {
            next.playback.prepare_for(adapter);
        }
        let frame = self.playback.frame(adapter)?;
        let sphere = frame.sphere.map(|sphere| Seen { sphere, view: self.view() });
        Some(Picture { texture: frame.texture, colors: frame.colors, sphere })
    }
}

pub struct Loaded {
    pub player: Player,
    pub video: VideoFormat,
    pub audio: AudioFormat,
    pub live: Option<Arc<LiveSource>>,
    streams: Streams,
}

enum Streams {
    Whole { video: Stream, audio: Stream },
    Live { video: LiveTrack, audio: LiveTrack, timing: LiveTiming },
}

impl Loaded {
    pub async fn load(
        youtube: &Arc<YouTube>,
        video_id: &str,
        rows: Rows,
        hdr: Hdr,
        av1: Av1,
        audio: &AudioWish,
    ) -> Result<Self> {
        let started = Instant::now();
        let player = youtube.player(video_id).await?;
        note_start(&player);
        Self::load_player(youtube, player, rows, hdr, av1, audio, started).await
    }

    // An ad's own video is asked for as YouTube expects it.
    pub async fn load_ad(youtube: &Arc<YouTube>, video_id: &str, rows: u32) -> Result<Self> {
        let started = Instant::now();
        let player = youtube.plain_player(video_id).await?;
        let (hdr, audio) = (Hdr::default(), AudioWish::default());
        Self::load_player(youtube, player, Rows::Shown(rows), hdr, Av1::Auto, &audio, started).await
    }

    async fn load_player(
        youtube: &Arc<YouTube>,
        mut player: Player,
        rows: Rows,
        hdr: Hdr,
        av1: Av1,
        audio: &AudioWish,
        started: Instant,
    ) -> Result<Self> {
        keep_playable(&mut player).await;
        player.prefer_av1(av1);
        let rows = rows.of(&player);
        let loaded = match timing(&player) {
            Some(timing) => Self::load_live(youtube, player, timing, rows, hdr, audio).await?,
            None => Self::load_streams(youtube, player, rows, hdr, audio).await?,
        };
        let id = Video(&loaded.player.video_id);
        log::info!("{id} is ready after {:.1?}: {}", started.elapsed(), loaded.describe());
        Ok(loaded)
    }

    // For the log.
    fn describe(&self) -> String {
        let (video, audio) = (&self.video, &self.audio);
        let mut text = format!("{}x{}, {} fps, {:?}", video.width, video.height, video.frame_rate, video.codec);
        let marks = [(video.is_hdr, "HDR"), (video.sphere.is_some(), "360 degrees"), (self.live.is_some(), "live")];
        for (_, mark) in marks.into_iter().filter(|(is_so, _)| *is_so) {
            text.push_str(", ");
            text.push_str(mark);
        }
        let codec = if audio.is_opus { "Opus" } else { "AAC" };
        format!("{text}, sound {codec} with {} kbit/s", audio.bitrate / 1000)
    }

    async fn load_live(
        youtube: &Arc<YouTube>,
        mut player: Player,
        timing: LiveTiming,
        rows: u32,
        hdr: Hdr,
        audio: &AudioWish,
    ) -> Result<Self> {
        let source = LiveSource::find(youtube, &mut player).await?;
        let (video, audio) = Self::choose(&player, rows, hdr, audio)?;
        // A live stream keeps the sound it starts with.
        player.audios.retain(|format| format.track == audio.track && format.taste() == audio.taste());
        player.audio_tracks.clear();
        let (video_track, audio_track) = source.tracks(&player, &video, &audio).await?;
        let streams = Streams::Live { video: video_track, audio: audio_track, timing };
        Ok(Self { player, video, audio, live: Some(source), streams })
    }

    // An upright video's quality is named after its width, so that's what `rows` counts here.
    pub async fn load_short(
        youtube: &YouTube,
        link: &ShortLink,
        rows: u32,
        hdr: Hdr,
        av1: Av1,
        audio: &AudioWish,
    ) -> Result<Self> {
        let started = Instant::now();
        let mut player = youtube.short_player(link).await?;
        keep_playable(&mut player).await;
        player.prefer_av1(av1);
        let loaded = Self::load_streams(youtube, player, rows, hdr, audio).await?;
        let id = Video(&loaded.player.video_id);
        log::info!("the Short {id} is ready after {:.1?}: {}", started.elapsed(), loaded.describe());
        Ok(loaded)
    }

    // Nothing for a video that can't start right away, or not without an ad.
    pub async fn load_preview(youtube: &YouTube, video_id: &str, rows: u32) -> Result<Option<Self>> {
        let mut player = youtube.preview_player(video_id).await?;
        keep_playable(&mut player).await;
        let is_first = |place: BreakPlace| matches!(place, BreakPlace::During { start, .. } if start <= 0.0);
        let has_ad = !player.ads.is_empty() || player.breaks.iter().any(|planned| is_first(planned.place));
        if has_ad || player.available_at.is_some() {
            return Ok(None);
        }
        let rows = Rows::Shown(rows).of(&player);
        Self::load_streams(youtube, player, rows, Hdr::default(), &AudioWish::default()).await.map(Some)
    }

    async fn load_streams(youtube: &YouTube, player: Player, rows: u32, hdr: Hdr, audio: &AudioWish) -> Result<Self> {
        let (video, audio) = Self::choose(&player, rows, hdr, audio)?;
        let (video_stream, audio_stream) = youtube.streams(&player, &video, &audio).await?;
        let streams = Streams::Whole { video: video_stream, audio: audio_stream };
        Ok(Self { player, video, audio, live: None, streams })
    }

    fn choose(player: &Player, rows: u32, hdr: Hdr, audio: &AudioWish) -> Result<(VideoFormat, AudioFormat)> {
        let video = hdr.best(player, rows).or_else(|| player.videos.first());
        let formats = video.cloned().zip(audio.choose(player).cloned());
        formats.context("YouTube didn't send a playable stream for this video")
    }

    pub fn open(&self, backend: &Backend, options: &Options, next: Option<Arc<Screen>>) -> Result<Arc<Screen>> {
        let client = backend.youtube.client().clone();
        let playback = match &self.streams {
            Streams::Whole { video, audio } => {
                let tracks = Tracks {
                    video: location(video.clone()),
                    sphere: sphere(&self.video),
                    audio: location(audio.clone()),
                };
                Playback::open(&backend.runtime, client, tracks, options)?
            }
            Streams::Live { video, audio, timing } => {
                let can_go_back = timing.is_over || timing.window > 0.0;
                let start = Some(options.start).filter(|&start| can_go_back && start > 0.0);
                let tracks = LiveTracks { video: video.clone(), audio: audio.clone(), timing: timing.clone(), start };
                Playback::open_live(&backend.runtime, client, tracks, options)?
            }
        };
        Ok(Arc::new(Screen::new(playback, next)))
    }
}

// For whoever reads the log to find out why a video starts late.
fn note_start(player: &Player) {
    let wait = player.available_at.map_or(Duration::ZERO, |at| at.saturating_duration_since(StdInstant::now()));
    log::info!(
        "a video: {} ads before it, {} breaks, held back for {:.1} s, {} additions of extensions",
        player.ads.len(),
        player.breaks.len(),
        wait.as_secs_f64(),
        if player.has_additions { "with" } else { "without" }
    );
}

pub fn sphere(format: &VideoFormat) -> Option<SphereFormat> {
    let sphere = format.sphere.filter(|_| SYSTEM.has_spheres);
    sphere.map(|sphere| SphereFormat { is_mesh: sphere.is_mesh, eye: sphere.left_eye() })
}

pub fn location(stream: Stream) -> Location {
    Location {
        url: stream.url,
        user_agent: stream.user_agent,
        available_at: stream.available_at.map(Instant::from_std),
    }
}

// The website turns loud videos down to YouTube's reference level, and never turns quiet ones up.
pub fn normalization(loudness_db: Option<f64>) -> f32 {
    10_f64.powf(-loudness_db.unwrap_or(0.0).max(0.0) / 20.0) as f32
}

use std::sync::Arc;

use anyhow::{Context, Result};
use ferristube_innertube::{
    AudioFormat, Av1, LiveSession, LiveState, LiveStream, OfflineVideo, Player, Stream, VideoFormat, YouTube,
};
use ferristube_player::{LiveAddress, LiveTiming, LiveTrack, Location, Manifest, ManifestVideo, Renewed, SphereFormat};

use crate::hdr::keep_playable;
use crate::screen::{location, sphere};

const NO_STREAM: &str = "YouTube didn't send a playable stream for this video";

// Where a live video's tracks come from.
pub struct LiveSource {
    youtube: Arc<YouTube>,
    session: Arc<LiveSession>,
    // Only for a stream that YouTube sends no formats for.
    manifest: Option<Manifest>,
}

#[derive(Clone)]
enum Wanted {
    Video(VideoFormat),
    Audio(AudioFormat),
}

// What the playback can switch to.
pub enum Track {
    // With its shape, if it goes all around the person.
    Whole(Location, Option<SphereFormat>),
    Live(LiveTrack),
}

impl LiveSource {
    // Gives the player formats if it has none.
    pub async fn find(youtube: &Arc<YouTube>, player: &mut Player) -> Result<Arc<Self>> {
        let session = LiveSession::new(youtube.clone(), &player.video_id);
        let manifest = if player.videos.is_empty() || player.audios.is_empty() {
            let stream = youtube.live_manifest(player).await?.context(NO_STREAM)?;
            let manifest = Manifest::fetch(youtube.client(), &location(stream)).await?;
            (player.videos, player.audios) = formats(&manifest);
            Some(manifest)
        } else {
            None
        };
        Ok(Arc::new(Self { youtube: youtube.clone(), session, manifest }))
    }

    pub async fn tracks(
        self: &Arc<Self>,
        player: &Player,
        video: &VideoFormat,
        audio: &AudioFormat,
    ) -> Result<(LiveTrack, LiveTrack)> {
        tokio::try_join!(self.video(player, video), self.track(player, Wanted::Audio(audio.clone())))
    }

    pub async fn video(self: &Arc<Self>, player: &Player, format: &VideoFormat) -> Result<LiveTrack> {
        self.track(player, Wanted::Video(format.clone())).await
    }

    async fn track(self: &Arc<Self>, player: &Player, wanted: Wanted) -> Result<LiveTrack> {
        let address = match (&self.manifest, &wanted) {
            (Some(manifest), wanted) => wanted.address_in(manifest).context(NO_STREAM)?,
            (None, Wanted::Video(format)) => numbered(self.youtube.video_stream(player, format).await?),
            (None, Wanted::Audio(format)) => numbered(self.youtube.audio_stream(player, format).await?),
        };
        let source = self.clone();
        let renew = Arc::new(move || {
            let (source, wanted) = (source.clone(), wanted.clone());
            Box::pin(async move { source.renew(&wanted).await }) as _
        });
        Ok(LiveTrack { address, renew })
    }

    async fn renew(&self, wanted: &Wanted) -> Result<Renewed> {
        if self.manifest.is_some() {
            let LiveStream { stream, is_live } = self.session.manifest().await?;
            let address = match stream {
                Some(stream) => wanted.address_in(&Manifest::fetch(self.youtube.client(), &location(stream)).await?),
                None => None,
            };
            return Ok(Renewed { address, is_live });
        }
        let LiveStream { stream, is_live } = match wanted {
            Wanted::Video(format) => self.session.video(format).await?,
            Wanted::Audio(format) => self.session.audio(format).await?,
        };
        Ok(Renewed { address: stream.map(numbered), is_live })
    }
}

impl Wanted {
    fn address_in(&self, manifest: &Manifest) -> Option<LiveAddress> {
        let best = manifest.videos.first()?;
        match self {
            Self::Video(format) => {
                let same = manifest.videos.iter().find(|video| label(video) == format.label);
                Some(same.unwrap_or(best).address.clone())
            }
            Self::Audio(_) => {
                let mut group = manifest.audios.iter().filter(|audio| audio.group == best.audio);
                let first = group.clone().next()?;
                Some(group.find(|audio| audio.is_default).unwrap_or(first).address.clone())
            }
        }
    }
}

fn numbered(stream: Stream) -> LiveAddress {
    LiveAddress::Numbered(location(stream))
}

// Named the way YouTube names them.
fn label(video: &ManifestVideo) -> String {
    let rows = video.width.min(video.height);
    if video.frame_rate > 30 { format!("{rows}p{}", video.frame_rate) } else { format!("{rows}p") }
}

fn formats(manifest: &Manifest) -> (Vec<VideoFormat>, Vec<AudioFormat>) {
    let mut videos: Vec<VideoFormat> = Vec::with_capacity(manifest.videos.len());
    for video in &manifest.videos {
        let label = label(video);
        if videos.iter().all(|other| other.label != label) {
            let (mut format, _) = OfflineVideo { quality: Some(label), ..OfflineVideo::default() }.formats();
            (format.width, format.height, format.frame_rate) = (video.width, video.height, video.frame_rate);
            videos.push(format);
        }
    }
    let (_, audio) = OfflineVideo::default().formats();
    (videos, vec![audio])
}

// Nothing for a video that isn't live.
pub fn timing(player: &Player) -> Option<LiveTiming> {
    let live = player.live.as_ref()?;
    Some(LiveTiming {
        segment: live.segment,
        window: live.window,
        readahead: live.readahead,
        is_low_latency: live.is_low_latency(),
        is_over: live.state == LiveState::Processing,
    })
}

pub async fn video_track(
    youtube: &YouTube,
    live: Option<&Arc<LiveSource>>,
    player: &Player,
    format: &VideoFormat,
) -> Result<Track> {
    Ok(match live {
        Some(source) => Track::Live(source.video(player, format).await?),
        None => Track::Whole(location(youtube.video_stream(player, format).await?), sphere(format)),
    })
}

// For a video that has been open for hours, as YouTube's addresses stop working after a while. Comes with everything that
// YouTube says about it now, and with the closest quality there is.
pub async fn renewed_video(
    youtube: &YouTube,
    video_id: &str,
    format: &VideoFormat,
) -> Result<(Player, VideoFormat, Track)> {
    let mut player = youtube.player(video_id).await?;
    keep_playable(&mut player).await;
    player.prefer_av1(Av1::Auto);
    let same = player.videos.iter().chain(&player.hdr_videos).find(|other| other.label == format.label);
    let format = same.or_else(|| VideoFormat::best_for(&player.videos, format.quality)).context(NO_STREAM)?.clone();
    let track = video_track(youtube, None, &player, &format).await?;
    Ok((player, format, track))
}

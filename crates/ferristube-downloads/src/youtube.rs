use std::sync::Arc;

use anyhow::{Context, Result, bail, ensure};
use ferristube_innertube::{
    AudioFormat, AudioTaste, AudioTrack, CommentSource, Cue, Player, Stream, VideoCodec, VideoFacts, YouTube,
};
use ferristube_player::Location;
use futures::FutureExt;
use futures::future::BoxFuture;
use tokio::join;
use tokio::time::Instant;
use url::Url;

use crate::choice::{AudioOffer, CaptionOffer, Offer, VideoOffer};
use crate::comments::{MOST as MOST_COMMENTS, SavedComment};
use crate::site::{Container, Details, Site, SiteStream, SiteVideo, StreamId, Track};
use crate::video_id::VideoId;
use crate::youtube_details::read_details;

const LARGEST_THUMBNAIL: usize = 10 << 20;
const LARGEST_PICTURE: usize = 4 << 20;
// The first ones only exist for videos in HD.
const THUMBNAILS: &[&str] = &["maxresdefault", "hq720", "sddefault", "hqdefault"];
const JPEG: &[u8] = &[0xff, 0xd8, 0xff];

struct Video {
    youtube: Arc<YouTube>,
    player: Player,
    offer: Offer,
}

impl Site for Arc<YouTube> {
    fn video(&self, id: VideoId, has_agreed: bool) -> BoxFuture<'_, Result<Arc<dyn SiteVideo>>> {
        async move {
            if has_agreed {
                self.agree_to_warning(id.as_str());
            }
            let player = self.plain_player(id.as_str()).await?.finished()?;
            let offer = offer(&player);
            Ok(Arc::new(Video { youtube: self.clone(), player, offer }) as Arc<dyn SiteVideo>)
        }
        .boxed()
    }
}

fn offer(player: &Player) -> Offer {
    let videos = player.videos.iter().map(|format| VideoOffer {
        label: format.label.clone(),
        quality: format.quality,
        is_premium: format.is_premium,
        size: None,
    });
    let audio = |track: Option<&AudioTrack>| {
        let id = track.map(|track| &*track.id);
        let captions = &player.captions;
        let shown = [captions.default_for(id), captions.forced_for(id)];
        let mut shown: Vec<_> = shown.into_iter().flatten().map(|caption| caption.id.clone()).collect();
        shown.dedup();
        AudioOffer {
            track: id.map(str::to_owned),
            name: track.map(|track| track.name.clone()),
            // Reads "en" from "en.4".
            language: id.and_then(|id| Some(id.split_once('.')?.0.to_owned())),
            is_default: track.is_none_or(|track| track.is_default),
            is_original: track.is_none_or(|track| track.is_original),
            is_auto_dubbed: track.is_some_and(|track| track.is_auto_dubbed),
            loudness_db: format_of(player, id).and_then(|format| format.loudness_db),
            size: None,
            captions: shown,
        }
    };
    let captions = player.captions.tracks.iter().map(|track| CaptionOffer {
        id: track.id.clone(),
        name: track.name.clone(),
        language: track.language.clone(),
        is_auto_generated: track.is_auto_generated,
        is_right_to_left: track.is_right_to_left,
    });
    Offer {
        title: player.title.clone(),
        duration: player.duration,
        videos: videos.collect(),
        audios: match &*player.audio_tracks {
            [] => vec![audio(None)],
            tracks => tracks.iter().map(|track| audio(Some(track))).collect(),
        },
        captions: captions.collect(),
    }
}

fn format_of<'a>(player: &'a Player, track: Option<&str>) -> Option<&'a AudioFormat> {
    match track {
        Some(track) => AudioFormat::best_of_track(&player.audios, track, AudioTaste::default()),
        None => AudioFormat::best(&player.audios, AudioTaste::default()),
    }
}

impl SiteVideo for Video {
    fn offer(&self) -> &Offer {
        &self.offer
    }

    fn stream<'a>(&'a self, track: &'a Track) -> BoxFuture<'a, Result<SiteStream>> {
        async move {
            match track {
                Track::Video(label) => {
                    let format = self.player.videos.iter().find(|format| format.label == *label);
                    let format = format.context("this quality isn't there")?;
                    let stream = self.youtube.video_stream(&self.player, format).await?;
                    let is_webm = format.codec == VideoCodec::Vp9;
                    let stream = read(stream, if is_webm { Container::WebM } else { Container::Mp4 })?;
                    Ok(SiteStream { sphere: format.sphere, ..stream })
                }
                Track::Audio(track) => {
                    let format = format_of(&self.player, track.as_deref()).context("this audio track isn't there")?;
                    let stream = self.youtube.audio_stream(&self.player, format).await?;
                    read(stream, if format.is_opus { Container::WebM } else { Container::Mp4 })
                }
            }
        }
        .boxed()
    }

    fn details(&self) -> BoxFuture<'_, Result<Details>> {
        async move {
            let id = &self.player.video_id;
            let (page, facts) = join!(self.youtube.watch_page(id, None, None), self.youtube.video_facts(id));
            let page = page?;
            ensure!(!page.title.is_empty() || !page.channel.name.is_empty(), "YouTube has no page for this video");
            let mut missing = Vec::new();
            let facts = facts.unwrap_or_else(|error| {
                log::warn!("the facts about a download: {error:#}");
                missing.push("Category and tags".to_owned());
                VideoFacts::default()
            });
            Ok(read_details(page, facts, &self.player, missing))
        }
        .boxed()
    }

    fn comments<'a>(&'a self, token: &'a str) -> BoxFuture<'a, Result<Vec<SavedComment>>> {
        async move {
            let mut comments: Vec<SavedComment> = Vec::new();
            let mut next = Some(token.to_owned());
            while let Some(token) = next.take().filter(|_| comments.len() < MOST_COMMENTS) {
                let page = self.youtube.comments(CommentSource::Video, &token).await?;
                next = page.next.filter(|_| !page.threads.is_empty());
                comments.extend(page.threads.into_iter().map(Into::into));
            }
            comments.truncate(MOST_COMMENTS);
            Ok(comments)
        }
        .boxed()
    }

    fn thumbnail(&self) -> BoxFuture<'_, Result<Vec<u8>>> {
        async move {
            for name in THUMBNAILS {
                let url = format!("https://i.ytimg.com/vi/{}/{name}.jpg", self.player.video_id);
                let Some(picture) = self.youtube.picture(&url, LARGEST_THUMBNAIL).await? else { continue };
                ensure!(picture.starts_with(JPEG), "the thumbnail isn't a JPEG file");
                return Ok(picture);
            }
            bail!("this video has no thumbnail")
        }
        .boxed()
    }

    fn picture<'a>(&'a self, address: &'a str) -> BoxFuture<'a, Result<Option<Vec<u8>>>> {
        self.youtube.picture(address, LARGEST_PICTURE).boxed()
    }

    fn captions<'a>(&'a self, id: &'a str) -> BoxFuture<'a, Result<Vec<Cue>>> {
        async move {
            let track = self.player.captions.tracks.iter().find(|track| track.id == id);
            let track = track.context("these captions aren't there")?;
            Ok(self.youtube.captions(&self.player, track, None).await?.cues().to_vec())
        }
        .boxed()
    }
}

// The address itself says which file it's for.
fn read(stream: Stream, usual: Container) -> Result<SiteStream> {
    let url = Url::parse(&stream.url).context("YouTube sent a damaged stream address")?;
    let value = |name: &str| url.query_pairs().find(|(key, _)| key == name).map(|(_, value)| value.into_owned());
    let container = match value("mime").as_deref().and_then(|mime| mime.split_once('/')) {
        Some((_, "webm")) => Container::WebM,
        Some((_, "mp4")) => Container::Mp4,
        _ => usual,
    };
    Ok(SiteStream {
        id: StreamId {
            format: [value("itag"), value("xtags")].into_iter().flatten().collect::<Vec<_>>().join(" "),
            modified: value("lmt"),
        },
        size: value("clen").and_then(|size| size.parse().ok()),
        container,
        sphere: None,
        location: Location {
            url: stream.url,
            user_agent: stream.user_agent,
            available_at: stream.available_at.map(Instant::from_std),
        },
    })
}

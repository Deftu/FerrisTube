use std::time::Duration;

use ferristube_link::{Queue, VideoId};

// What a TV starts with.
#[derive(Clone, Debug, PartialEq)]
pub struct Start {
    pub video: VideoId,
    pub position: Duration,
    // With the video as its current one. Otherwise the TV only gets the video.
    pub queue: Queue,
    pub speed: f32,
    // The language of the captions, if they're on.
    pub captions: Option<String>,
}

impl Start {
    pub fn video(video: VideoId) -> Self {
        Self { video, position: Duration::ZERO, queue: Queue::default(), speed: 1.0, captions: None }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Command {
    Open(Start),
    Play,
    Pause,
    Seek(Duration),
    Next,
    Previous,
    // In percent.
    Volume(u8),
    Speed(f32),
    // None turns them off.
    Captions { video: VideoId, language: Option<String> },
    // Only works while YouTube allows it.
    SkipAd,
    AddToQueue(VideoId),
    PlayNext(VideoId),
    RemoveFromQueue(VideoId),
    ClearQueue,
    // The TV answers with what it plays.
    Ask,
}

impl Command {
    // The name and the fields as YouTube's app on the TV knows them.
    pub(crate) fn fields(&self) -> (&'static str, Vec<(&'static str, String)>) {
        let video = |video: &VideoId| vec![("videoId", video.to_string())];
        match self {
            Self::Open(start) => {
                let is_current = |&at: &usize| start.queue.videos.get(at).is_some_and(|it| it.id == start.video);
                let (at, videos) = match start.queue.current.filter(is_current) {
                    Some(at) => (at, start.queue.videos.iter().map(|video| video.id.as_str()).collect::<Vec<_>>()),
                    None => (0, vec![start.video.as_str()]),
                };
                let fields = vec![
                    ("videoId", start.video.to_string()),
                    ("videoIds", videos.join(",")),
                    ("currentIndex", at.to_string()),
                    ("currentTime", start.position.as_secs().to_string()),
                ];
                ("setPlaylist", fields)
            }
            Self::Play => ("play", Vec::new()),
            Self::Pause => ("pause", Vec::new()),
            Self::Seek(position) => ("seekTo", vec![("newTime", format!("{:.1}", position.as_secs_f64()))]),
            Self::Next => ("next", Vec::new()),
            Self::Previous => ("previous", Vec::new()),
            Self::Volume(percent) => ("setVolume", vec![("volume", (*percent).min(100).to_string())]),
            Self::Speed(speed) => ("setPlaybackSpeed", vec![("playbackSpeed", speed.to_string())]),
            Self::Captions { video, language } => {
                let language = language.clone().unwrap_or_default();
                ("setSubtitlesTrack", vec![("videoId", video.to_string()), ("languageCode", language)])
            }
            Self::SkipAd => ("skipAd", Vec::new()),
            Self::AddToQueue(id) => ("addVideo", video(id)),
            Self::PlayNext(id) => ("insertVideo", video(id)),
            Self::RemoveFromQueue(id) => ("removeVideo", video(id)),
            Self::ClearQueue => ("clearPlaylist", Vec::new()),
            Self::Ask => ("getNowPlaying", Vec::new()),
        }
    }

    // Dragging a slider makes many of these, and only the last one matters.
    pub(crate) fn replaces(&self, earlier: &Self) -> bool {
        matches!(
            (self, earlier),
            (Self::Seek(_), Self::Seek(_)) | (Self::Volume(_), Self::Volume(_)) | (Self::Speed(_), Self::Speed(_))
        )
    }

    // Whether it may be sent again if nobody knows whether it has arrived.
    pub(crate) fn is_repeatable(&self) -> bool {
        !matches!(self, Self::Next | Self::Previous | Self::AddToQueue(_) | Self::PlayNext(_) | Self::SkipAd)
    }
}

use std::collections::{HashMap, HashSet};
use std::time::Duration;

use anyhow::Result;
use ferristube_innertube::Audience;
use ferristube_link::{Queue, VideoId};
use futures::StreamExt;
use futures::stream::iter;
use tokio::time::timeout;

use crate::backend::Backend;

const CHECKS_AT_ONCE: usize = 4;
const CHECK_PATIENCE: Duration = Duration::from_secs(6);
const MOST_SENT: usize = 1000;

// Who can see the videos that nobody here knew to be public. Everybody in the room sees what a TV plays.
#[derive(Default)]
pub struct Answers(HashMap<VideoId, Audience>);

// What may become of a video and its queue that are about to go to a TV.
pub enum Verdict {
    // Nobody has asked about these yet.
    LookUp(Vec<VideoId>),
    // It's unlisted, and the person hasn't said yet that such videos may go to a TV.
    Confirm,
    Stays(Audience),
    Goes(LeftOut),
}

// The videos of a queue that don't go along.
#[derive(Default)]
pub struct LeftOut {
    pub videos: HashSet<VideoId>,
    // Nobody is asked about a video that isn't the open one.
    pub has_unlisted: bool,
    pub has_others: bool,
}

impl LeftOut {
    pub fn has(&self, video: VideoId) -> bool {
        self.videos.contains(&video)
    }
}

impl Answers {
    // Nothing for a video that YouTube wasn't asked about.
    pub fn of(&self, video: VideoId) -> Option<Audience> {
        self.0.get(&video).copied()
    }

    // No answer in time counts as one too.
    pub fn expect(&mut self, videos: &[VideoId]) {
        self.0.extend(videos.iter().map(|&id| (id, Audience::Unknown)));
    }

    pub fn learn(&mut self, answers: Vec<(VideoId, Audience)>) {
        self.0.extend(answers);
    }

    // `doubtful` are the videos that nobody here knows to be public, with the open one. Its page can say that it's public
    // when YouTube's answer about the video doesn't. `sends_unlisted` is whether the person has said yes to those.
    pub fn judge(
        &self,
        open: VideoId,
        doubtful: &[VideoId],
        is_shown_as_public: bool,
        sends_unlisted: bool,
    ) -> Verdict {
        let unasked: Vec<_> = doubtful.iter().copied().filter(|&id| self.of(id).is_none()).collect();
        if !unasked.is_empty() {
            return Verdict::LookUp(unasked);
        }
        let mut left_out = LeftOut::default();
        for &id in doubtful {
            match self.of(id).unwrap_or(Audience::Unknown) {
                Audience::Everyone => continue,
                Audience::Unlisted if sends_unlisted => continue,
                Audience::Unknown if id == open && is_shown_as_public => continue,
                Audience::Unlisted if id == open => return Verdict::Confirm,
                audience if id == open => return Verdict::Stays(audience),
                Audience::Unlisted => left_out.has_unlisted = true,
                Audience::Private | Audience::Unknown => left_out.has_others = true,
            }
            left_out.videos.insert(id);
        }
        Verdict::Goes(left_out)
    }
}

// For a video that goes to a TV by itself, with what `ask_audience` said about it.
pub fn judge_one(video: VideoId, answers: Vec<(VideoId, Audience)>, sends_unlisted: bool) -> Verdict {
    let mut all = Answers::default();
    all.expect(&[video]);
    all.learn(answers);
    all.judge(video, &[video], false, sends_unlisted)
}

// The one that matters most comes first. `is_signed_out` is for videos that can be somebody else's.
pub fn ask_audience(
    backend: &Backend,
    videos: Vec<VideoId>,
    is_signed_out: bool,
) -> impl Future<Output = Result<Vec<(VideoId, Audience)>>> + use<> {
    let youtube = backend.youtube.clone();
    backend.run(async move {
        let cards = iter(videos).map(|id| {
            let youtube = youtube.clone();
            async move {
                let card = match is_signed_out {
                    true => youtube.video_card_signed_out(id.as_str()).await,
                    false => youtube.video_card(id.as_str()).await,
                };
                (id, card.map_or(Audience::Unknown, |card| card.audience))
            }
        });
        let mut cards = cards.buffer_unordered(CHECKS_AT_ONCE);
        let mut answers = Vec::new();
        let _ = timeout(CHECK_PATIENCE, async {
            while let Some(answer) = cards.next().await {
                answers.push(answer);
            }
        })
        .await;
        Ok(answers)
    })
}

// These were allowed to when they went to a TV from here.
#[derive(Default)]
pub struct Sent(HashSet<VideoId>);

impl Sent {
    pub fn has(&self, video: VideoId) -> bool {
        self.0.contains(&video)
    }

    pub fn note(&mut self, videos: impl IntoIterator<Item = VideoId>) {
        if self.0.len() > MOST_SENT {
            self.0.clear();
        }
        self.0.extend(videos);
    }
}

// Without the videos that may not go there.
pub fn part_of(queue: Queue, playing: VideoId, may_go: impl Fn(VideoId) -> bool) -> Queue {
    let next = queue.videos.iter().take(queue.next).filter(|video| may_go(video.id)).count();
    let videos: Vec<_> = queue.videos.into_iter().filter(|video| may_go(video.id)).collect();
    let current = videos.iter().position(|video| video.id == playing);
    Queue { videos, current, next }
}

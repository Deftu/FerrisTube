mod puzzle;
mod voter;

use std::path::PathBuf;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, anyhow, bail};
use ferristube_extension::{Dislikes, Extension, Info, Kind, OptionInfo, Options, Rating, VideoExtras};
use futures::FutureExt;
use futures::future::BoxFuture;
use moka::future::Cache;
use parking_lot::Mutex;
use reqwest::header::{RETRY_AFTER, USER_AGENT};
use reqwest::{Client, Error, Response, StatusCode};
use serde::Deserialize;

use crate::voter::Voter;

const SERVER: &str = "https://returnyoutubedislikeapi.com";
const CLIENT_NAME: &str = "video-client/1.0";
const TIMEOUT: Duration = Duration::from_secs(5);
const REMEMBERED_VIDEOS: u64 = 256;
const REMEMBERED_FOR: Duration = Duration::from_secs(15 * 60);

// The service allows 100 requests a minute and 10,000 a day.
const SHORTEST_PAUSE: Duration = Duration::from_secs(60);
const LONGEST_PAUSE: Duration = Duration::from_secs(60 * 60);

const SHARES: &str = "shares-ratings";

pub static INFO: Info = Info {
    id: "return-dislike",
    name: "Return YouTube Dislike",
    description: "Shows about how many dislikes a video has. returnyoutubedislike.com is told which videos you open.",
    credit: Some(("Return YouTube Dislike", "https://returnyoutubedislike.com")),
    license: None,
    is_on_by_default: true,
    options: &[OptionInfo {
        id: SHARES,
        name: "Share your likes and dislikes",
        description: Some(
            "Makes the count better for everyone. The service keeps each rating with a random ID and your IP address, but isn't told which YouTube account is yours.",
        ),
        kind: Kind::Switch { default: true },
    }],
};

#[derive(Deserialize)]
struct Votes {
    likes: i64,
    dislikes: i64,
}

pub struct ReturnDislike {
    client: Client,
    votes: Cache<String, Option<Dislikes>>,
    paused_until: Mutex<Option<Instant>>,
    voter: Voter,
}

impl ReturnDislike {
    // `id_file` keeps the random ID that ratings are shared under.
    pub fn new(client: Client, id_file: PathBuf) -> Self {
        let votes = Cache::builder().max_capacity(REMEMBERED_VIDEOS).time_to_live(REMEMBERED_FOR).build();
        let voter = Voter::new(client.clone(), id_file);
        Self { client, votes, paused_until: Mutex::default(), voter }
    }

    async fn fetch(&self, video_id: &str) -> Result<Option<Dislikes>> {
        if self.paused_until.lock().is_some_and(|until| Instant::now() < until) {
            bail!("Return YouTube Dislike asked for fewer requests");
        }
        let response = self
            .client
            .get(format!("{SERVER}/votes"))
            .query(&[("videoId", video_id)])
            .header(USER_AGENT, CLIENT_NAME)
            .timeout(TIMEOUT)
            .send()
            .await
            // It has the video in it, and other people can get to read the log.
            .map_err(Error::without_url)
            .context("asking Return YouTube Dislike for votes")?;
        match response.status() {
            StatusCode::NOT_FOUND => return Ok(None),
            StatusCode::TOO_MANY_REQUESTS => *self.paused_until.lock() = Some(Instant::now() + pause(&response)),
            _ => {}
        }
        let response = response.error_for_status().map_err(Error::without_url);
        let response = response.context("asking Return YouTube Dislike for votes")?;
        let votes = response.json().await.map_err(Error::without_url);
        let votes: Votes = votes.context("reading Return YouTube Dislike's answer")?;
        Ok(Some(Dislikes { likes: votes.likes.max(0) as u64, dislikes: votes.dislikes.max(0) as u64 }))
    }
}

fn pause(response: &Response) -> Duration {
    let seconds = response.headers().get(RETRY_AFTER).and_then(|value| value.to_str().ok()?.parse().ok());
    seconds.map_or(SHORTEST_PAUSE, Duration::from_secs).clamp(SHORTEST_PAUSE, LONGEST_PAUSE)
}

impl Extension for ReturnDislike {
    fn info(&self) -> &'static Info {
        &INFO
    }

    fn has_branding(&self) -> bool {
        false
    }

    fn has_dislikes(&self) -> bool {
        true
    }

    fn video<'a>(
        &'a self,
        video_id: &'a str,
        _length: Option<f64>,
        _options: &'a Options,
    ) -> BoxFuture<'a, Result<VideoExtras>> {
        async move {
            let dislikes = self.votes.try_get_with_by_ref(video_id, self.fetch(video_id)).await;
            let dislikes = dislikes.map_err(|error| anyhow!("{error:#}"))?;
            Ok(VideoExtras { dislikes, ..VideoExtras::default() })
        }
        .boxed()
    }

    fn rate<'a>(&'a self, video_id: &'a str, rating: Rating, options: &'a Options) -> BoxFuture<'a, Result<()>> {
        let value = match rating {
            Rating::Liked => 1,
            Rating::Disliked => -1,
            Rating::None => 0,
        };
        async move { if options.is_on(&INFO, SHARES) { self.voter.vote(video_id, value).await } else { Ok(()) } }
            .boxed()
    }
}

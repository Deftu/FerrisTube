use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context, Result};
use ferristube_account::Identity;
use serde_json::{Value, json};
use tokio::sync::Mutex;
use tokio::time::Instant;
use url::Url;

use crate::api::YouTube;
use crate::edit::EditFailure;
use crate::format::{AudioFormat, Source, Stream, VideoCodec, VideoFormat};
use crate::json::{array, find, image, number, text};
use crate::player::{Player, Refused};

// What the website's player assumes where YouTube says nothing.
const SEGMENT: f64 = 5.0;
const WINDOW: f64 = 14400.0;
const READAHEAD: f64 = 3.0;
const CHECK_AFTER: f64 = 15.0;
const SLATE_WIDTH: u64 = 1280;
// Both tracks of a stream need new addresses at the same moment.
const ANSWER_LASTS: Duration = Duration::from_secs(10);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LiveState {
    Now,
    // Over, but YouTube hasn't made a normal video of it yet.
    Processing,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LiveLatency {
    Normal,
    Low,
    UltraLow,
}

#[derive(Clone, Debug)]
pub struct Live {
    pub state: LiveState,
    // A finished video that everyone watches at the same time.
    pub is_premiere: bool,
    // How long a segment of the stream is, in seconds.
    pub segment: f64,
    // How far back it goes, in seconds. 0 means that there is no going back.
    pub window: f64,
    // How many segments to stay behind the live edge.
    pub readahead: u32,
    pub latency: LiveLatency,
    manifest: Option<String>,
}

impl Live {
    pub(crate) fn read(response: &Value) -> Option<Self> {
        let details = &response["videoDetails"];
        let state = if details["isPostLiveDvr"] == true {
            LiveState::Processing
        } else if details["isLive"] == true {
            LiveState::Now
        } else {
            return None;
        };
        let streaming = &response["streamingData"];
        let formats = array(&streaming["adaptiveFormats"]);
        let of_formats = |key: &str| {
            let numbers = formats.iter().filter_map(|format| number(&format[key]));
            numbers.filter(|number| number.is_finite() && *number > 0.0).reduce(f64::max)
        };
        let class = details["latencyClass"].as_str().unwrap_or_default();
        let latency = if class.ends_with("ULTRALOW") || class.ends_with("ULTRA_LOW") {
            LiveLatency::UltraLow
        } else if class.ends_with("LOW") || details["isLowLatencyLiveStream"] == true {
            LiveLatency::Low
        } else {
            LiveLatency::Normal
        };
        let can_go_back = state == LiveState::Processing || details["isLiveDvrEnabled"] == true;
        Some(Self {
            state,
            is_premiere: details["isLiveContent"] == false,
            segment: of_formats("targetDurationSec").unwrap_or(SEGMENT),
            window: if can_go_back { of_formats("maxDvrDurationSec").unwrap_or(WINDOW) } else { 0.0 },
            readahead: number(&details["liveChunkReadahead"]).unwrap_or(READAHEAD).clamp(1.0, 8.0) as u32,
            latency,
            manifest: streaming["hlsManifestUrl"].as_str().map(str::to_owned),
        })
    }

    pub fn is_low_latency(&self) -> bool {
        self.latency != LiveLatency::Normal
    }

    pub(crate) fn has_manifest(&self) -> bool {
        self.manifest.is_some()
    }

    // What the website's player calls this in its reports.
    pub(crate) fn report_name(&self) -> &'static str {
        match self.state {
            LiveState::Processing => "post",
            LiveState::Now if self.window > 0.0 => "dvr",
            LiveState::Now if self.is_premiere => "lp",
            LiveState::Now => "live",
        }
    }
}

// A stream or premiere that hasn't started.
#[derive(Clone, Debug)]
pub struct Upcoming {
    pub video_id: String,
    pub title: String,
    pub is_premiere: bool,
    // In seconds since 1970.
    pub starts_at: Option<i64>,
    // Reads like "Live in 3 hours".
    pub headline: Option<String>,
    // Reads like "December 30 at 6:00 PM".
    pub detail: Option<String>,
    pub picture: Option<String>,
    // Nothing where YouTube doesn't offer one.
    pub reminder: Option<Reminder>,
    // When to look again whether it has started, in seconds.
    pub check_after: f64,
}

// What "Notify me" does.
#[derive(Clone, Debug)]
pub struct Reminder {
    pub is_set: bool,
    add: Option<ReminderCommand>,
    remove: Option<ReminderCommand>,
}

#[derive(Clone, Debug)]
struct ReminderCommand {
    endpoint: String,
    params: String,
}

impl Upcoming {
    fn read(response: &Value) -> Option<Self> {
        let details = &response["videoDetails"];
        let playability = &response["playabilityStatus"];
        let is_offline = playability["status"] == "LIVE_STREAM_OFFLINE";
        if details["isUpcoming"] != true && !(is_offline && find(response, "upcomingEventData").is_some()) {
            return None;
        }
        let streamability = &playability["liveStreamability"]["liveStreamabilityRenderer"];
        let slate = &streamability["offlineSlate"]["liveStreamOfflineSlateRenderer"];
        let event = find(response, "upcomingEventData").unwrap_or(&Value::Null);
        let broadcast = &response["microformat"]["playerMicroformatRenderer"]["liveBroadcastDetails"];
        let written = broadcast["startTimestamp"].as_str().and_then(|time| time.parse::<jiff::Timestamp>().ok());
        let starts_at = [&slate["scheduledStartTime"], &event["startTime"]];
        let starts_at = starts_at.into_iter().find_map(number).map(|time| time as i64);
        Some(Self {
            video_id: details["videoId"].as_str().unwrap_or_default().to_owned(),
            title: details["title"].as_str().unwrap_or_default().to_owned(),
            is_premiere: details["isLiveContent"] == false,
            starts_at: starts_at.or(written.map(|time| time.as_second())),
            headline: text(&slate["mainText"]).or_else(|| text(&playability["reason"])),
            detail: text(&slate["subtitleText"]).or_else(|| text(&event["upcomingEventText"])),
            picture: image(&slate["thumbnail"], SLATE_WIDTH).or_else(|| image(&details["thumbnail"], SLATE_WIDTH)),
            reminder: Reminder::read(response),
            check_after: number(&streamability["pollDelayMs"]).map_or(CHECK_AFTER, |delay| delay / 1000.0).max(5.0),
        })
    }
}

impl Reminder {
    fn read(response: &Value) -> Option<Self> {
        let toggle = find(response, "toggleButtonRenderer").filter(|toggle| {
            find(toggle, "addUpcomingEventReminderEndpoint").is_some()
                || find(toggle, "removeUpcomingEventReminderEndpoint").is_some()
        });
        let source = toggle.unwrap_or(response);
        let add = ReminderCommand::read(source, "addUpcomingEventReminderEndpoint", "add_upcoming_event_reminder");
        let remove =
            ReminderCommand::read(source, "removeUpcomingEventReminderEndpoint", "remove_upcoming_event_reminder");
        if add.is_none() && remove.is_none() {
            return None;
        }
        let is_set = toggle
            .and_then(|toggle| toggle["isToggled"].as_bool())
            .or_else(|| find(response, "isReminderSet")?.as_bool())
            .unwrap_or(add.is_none());
        Some(Self { is_set, add, remove })
    }
}

impl ReminderCommand {
    fn read(response: &Value, command: &str, name: &str) -> Option<Self> {
        let params = find(response, command)?["params"].as_str()?.to_owned();
        Some(Self { endpoint: format!("notification/{name}"), params })
    }
}

impl YouTube {
    // For a video that was refused because it isn't live, see `Refused::is_offline`. Nothing if it's
    // not going to start.
    pub async fn upcoming(&self, video_id: &str) -> Result<Option<Upcoming>> {
        let body = self.about_video(video_id);
        let response = self.web("player", body).await.context("asking YouTube when the video starts")?;
        Ok(Upcoming::read(&response))
    }

    // Returns the reminder as it is now.
    pub async fn set_reminder(
        &self,
        who: &Identity,
        reminder: &Reminder,
        is_set: bool,
    ) -> Result<Reminder, EditFailure> {
        let command = if is_set { &reminder.add } else { &reminder.remove };
        let command = command.as_ref().context("YouTube doesn't offer this reminder").map_err(EditFailure::Refused)?;
        self.edit(who, &command.endpoint, json!({"params": command.params})).await?;
        Ok(Reminder { is_set, ..reminder.clone() })
    }

    // An HLS stream, for when a live video has no other formats.
    pub async fn live_manifest(&self, player: &Player) -> Result<Option<Stream>> {
        let Some(manifest) = player.live.as_ref().and_then(|live| live.manifest.as_deref()) else { return Ok(None) };
        let mut url = Url::parse(manifest).context("YouTube sent a damaged stream address")?;
        let challenge = url.path().split_once("/n/").and_then(|(_, rest)| rest.split('/').next()).map(str::to_owned);
        if let Some(challenge) = challenge {
            // The solver only knows challenges in a query.
            let question = Url::parse_with_params("https://manifest.googlevideo.com/", [("n", &challenge)])?;
            let format = VideoFormat {
                label: String::new(),
                quality: 0,
                width: 0,
                height: 0,
                frame_rate: 0,
                codec: VideoCodec::H264,
                is_premium: false,
                is_hdr: false,
                sphere: None,
                source: Source { url: question.into(), signature: None },
            };
            let answer = Url::parse(&self.video_stream(player, &format).await?.url)?;
            let answer = answer.query_pairs().find(|(name, _)| name == "n").map(|(_, value)| value.into_owned());
            let answer = answer.context("the solver gave no answer")?;
            let path = url.path().replacen(&format!("/n/{challenge}"), &format!("/n/{answer}"), 1);
            url.set_path(&path);
        }
        Ok(Some(Stream { url: url.into(), user_agent: player.user_agent, available_at: player.available_at }))
    }
}

// Where a track of a live stream is now.
pub struct LiveStream {
    // Nothing if YouTube no longer has the stream in this quality.
    pub stream: Option<Stream>,
    pub is_live: bool,
}

// Asks for a live video again, for new addresses or to see whether it's over.
pub struct LiveSession {
    youtube: Arc<YouTube>,
    video_id: String,
    answer: Mutex<Option<(Instant, Option<Player>)>>,
}

impl LiveSession {
    pub fn new(youtube: Arc<YouTube>, video_id: &str) -> Arc<Self> {
        Arc::new(Self { youtube, video_id: video_id.to_owned(), answer: Mutex::default() })
    }

    pub async fn video(&self, format: &VideoFormat) -> Result<LiveStream> {
        let Some(player) = self.ask().await? else { return Ok(LiveStream { stream: None, is_live: false }) };
        let same = |other: &&VideoFormat| other.label == format.label && other.codec == format.codec;
        let offered = || player.videos.iter().chain(&player.hdr_videos);
        let found = offered().find(same);
        let found = found.or_else(|| offered().find(|other| other.label == format.label));
        let stream = match found.or_else(|| VideoFormat::best_for(&player.videos, format.quality)) {
            Some(format) => Some(self.youtube.video_stream(&player, format).await?),
            None => None,
        };
        Ok(LiveStream { stream, is_live: player.is_live() })
    }

    pub async fn audio(&self, format: &AudioFormat) -> Result<LiveStream> {
        let Some(player) = self.ask().await? else { return Ok(LiveStream { stream: None, is_live: false }) };
        let of_track = || player.audios.iter().filter(|other| other.track == format.track);
        let found = of_track().find(|other| other.is_opus == format.is_opus && other.taste() == format.taste());
        let stream = match found.or_else(|| of_track().next()).or_else(|| player.audios.first()) {
            Some(format) => Some(self.youtube.audio_stream(&player, format).await?),
            None => None,
        };
        Ok(LiveStream { stream, is_live: player.is_live() })
    }

    // As above, for a stream that only comes as a manifest.
    pub async fn manifest(&self) -> Result<LiveStream> {
        let Some(player) = self.ask().await? else { return Ok(LiveStream { stream: None, is_live: false }) };
        Ok(LiveStream { stream: self.youtube.live_manifest(&player).await?, is_live: player.is_live() })
    }

    // Nothing if the video is no longer a stream.
    async fn ask(&self) -> Result<Option<Player>> {
        let mut answer = self.answer.lock().await;
        if let Some((at, player)) = &*answer
            && at.elapsed() < ANSWER_LASTS
        {
            return Ok(player.clone());
        }
        let player = match self.youtube.player(&self.video_id).await {
            Ok(player) => player.live.is_some().then_some(player),
            Err(error) if error.is::<Refused>() => None,
            Err(error) => return Err(error),
        };
        *answer = Some((Instant::now(), player.clone()));
        Ok(player)
    }
}

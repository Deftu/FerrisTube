use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::time::Duration;

use anyhow::{Context, Error, Result, anyhow};
use reqwest::header::{CONTENT_TYPE, USER_AGENT};
use reqwest::{Client, RequestBuilder, Response, StatusCode};
use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::from_slice;
use tokio::time::timeout;
use url::Url;
use url::form_urlencoded::Serializer;

use crate::body::read;
use crate::command::Command;
use crate::frames::{Frames, LONGEST};
use crate::message::Message;
use crate::screen::ScreenId;

const TIMEOUT: Duration = Duration::from_secs(12);
// YouTube says something about every 30 seconds, if only that nothing has happened.
pub const QUIET: Duration = Duration::from_secs(100);
const LONGEST_ANSWER: usize = 64 << 10;
const LONGEST_TOKEN: usize = 2048;
const FORM: &str = "application/x-www-form-urlencoded";
const AGENT: &str = concat!("FerrisTube/", env!("CARGO_PKG_VERSION"));
// What the TV can count on: a queue, and other speeds.
const ABILITIES: &str = "que,vsp";
// How YouTube calls a remote control that runs on a computer.
const APP: &str = "youtube-desktop";
const DEVICE: &str = "REMOTE_CONTROL";

pub enum Fault {
    // The key for the screen is too old.
    Expired,
    // YouTube doesn't know the connection any more.
    Unbound,
    Refused(StatusCode),
    Broken(Error),
}

// The service of YouTube that passes messages between its app on a TV and whoever controls it. It's never told the
// account.
pub struct Lounge {
    client: Client,
    // Ends with a slash.
    base: Url,
    // What the TV shows.
    name: String,
    // Tells this remote control apart from others. A new one whenever the app starts.
    id: String,
}

pub struct LinkedScreen {
    pub screen: ScreenId,
    pub name: String,
}

// One connection to one screen.
pub struct Channel {
    session: String,
    group: String,
    token: String,
    requests: AtomicU32,
    pub heard: AtomicU64,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Screen {
    screen_id: ScreenId,
    #[serde(default)]
    name: String,
    #[serde(default)]
    lounge_token: String,
}

#[derive(Deserialize)]
struct OneScreen {
    screen: Screen,
}

#[derive(Deserialize)]
struct Screens {
    screens: Vec<Screen>,
}

impl Lounge {
    pub fn new(client: Client, base: Url, name: String) -> Self {
        Self { client, base, name, id: format!("{:032x}", rand::random::<u128>()) }
    }

    fn url(&self, path: &str) -> Result<Url, Fault> {
        self.base.join(path).map_err(|error| Fault::Broken(error.into()))
    }

    async fn answer(&self, request: RequestBuilder, limit: Duration) -> Result<Response, Fault> {
        let response = match timeout(limit, request.header(USER_AGENT, AGENT).send()).await {
            Ok(Ok(response)) => response,
            // The address has the key of the screen in it.
            Ok(Err(error)) => return Err(Fault::Broken(error.without_url().into())),
            Err(_) => return Err(Fault::Broken(anyhow!("YouTube doesn't answer"))),
        };
        match response.status() {
            status if status.is_success() => Ok(response),
            StatusCode::UNAUTHORIZED => Err(Fault::Expired),
            StatusCode::BAD_REQUEST | StatusCode::NOT_FOUND | StatusCode::GONE => Err(Fault::Unbound),
            status if status.is_server_error() => Err(Fault::Broken(anyhow!("YouTube answers with {status}"))),
            status => Err(Fault::Refused(status)),
        }
    }

    async fn post(&self, url: Url, form: &[(&str, &str)]) -> Result<Response, Fault> {
        let form = Serializer::new(String::new()).extend_pairs(form).finish();
        self.answer(self.client.post(url).header(CONTENT_TYPE, FORM).body(form), TIMEOUT).await
    }

    async fn ask<T: DeserializeOwned>(&self, path: &str, form: &[(&str, &str)]) -> Result<T, Fault> {
        let answer = self.post(self.url(path)?, form).await?;
        read_all(answer, LONGEST_ANSWER)
            .await
            .and_then(|answer| from_slice(&answer).context("an answer about a screen"))
            .map_err(Fault::Broken)
    }

    // Of the code that the TV shows.
    pub async fn screen_of(&self, code: &str) -> Result<LinkedScreen, Fault> {
        let OneScreen { screen } = self.ask("pairing/get_screen", &[("pairing_code", code)]).await?;
        Ok(LinkedScreen { screen: screen.screen_id, name: screen.name })
    }

    // The key that opens a connection to the screen. It lasts for about two weeks.
    pub async fn token(&self, screen: &ScreenId) -> Result<String, Fault> {
        let form = [("screen_ids", screen.as_str())];
        let Screens { screens } = self.ask("pairing/get_lounge_token_batch", &form).await?;
        let found = screens.into_iter().find(|found| found.screen_id == *screen).map(|found| found.lounge_token);
        let is_token = |token: &String| {
            (1..=LONGEST_TOKEN).contains(&token.len()) && token.bytes().all(|byte| byte.is_ascii_graphic())
        };
        // It leaves out the ones that it doesn't know any more.
        found.filter(is_token).ok_or(Fault::Unbound)
    }

    // Also returns the first messages, which say what the TV does now.
    pub async fn connect(&self, token: String) -> Result<(Channel, Vec<Message>), Fault> {
        let mut url = self.url("bc/bind")?;
        url.query_pairs_mut().extend_pairs([
            ("RID", "1"),
            ("VER", "8"),
            ("CVER", "1"),
            ("auth_failure_option", "send_error"),
        ]);
        let form = [
            ("app", APP),
            ("device", DEVICE),
            ("mdx-version", "3"),
            ("name", &self.name),
            ("id", &self.id),
            ("capabilities", ABILITIES),
            ("ui", "false"),
            ("theme", "cl"),
            ("loungeIdToken", &token),
        ];
        let answer = self.post(url, &form).await?;
        let (session, group, messages) = read_first(answer).await.map_err(Fault::Broken)?;
        let heard = messages.iter().map(|message| message.id).max().unwrap_or_default();
        let channel = Channel { session, group, token, requests: AtomicU32::new(1), heard: heard.into() };
        Ok((channel, messages))
    }

    fn channel_url(&self, channel: &Channel, request: &str) -> Result<Url, Fault> {
        let mut url = self.url("bc/bind")?;
        url.query_pairs_mut().extend_pairs([
            ("RID", request),
            ("SID", &channel.session),
            ("gsessionid", &channel.group),
            ("loungeIdToken", &channel.token),
            ("AID", &channel.heard.load(Ordering::Relaxed).to_string()),
            ("name", &self.name),
            ("app", APP),
            ("device", DEVICE),
            ("VER", "8"),
            ("CVER", "1"),
            ("v", "2"),
        ]);
        Ok(url)
    }

    // Stays open, and messages come in as they are said.
    pub async fn listen(&self, channel: &Channel) -> Result<Response, Fault> {
        let mut url = self.channel_url(channel, "rpc")?;
        url.query_pairs_mut().append_pair("CI", "0").append_pair("TYPE", "xmlhttp");
        self.answer(self.client.get(url), QUIET).await
    }

    pub async fn command(&self, channel: &Channel, command: &Command) -> Result<(), Fault> {
        let place = channel.requests.fetch_add(1, Ordering::Relaxed);
        let url = self.channel_url(channel, &(place + 1).to_string())?;
        let (name, fields) = command.fields();
        let place = place.to_string();
        let fields: Vec<_> = fields.into_iter().map(|(key, value)| (format!("req0_{key}"), value)).collect();
        let mut form = vec![("count", "1"), ("ofs", &place), ("req0__sc", name)];
        form.extend(fields.iter().map(|(key, value)| (key.as_str(), value.as_str())));
        self.post(url, &form).await.map(drop)
    }

    // The TV plays on, and only this remote control is gone.
    pub async fn leave(&self, channel: &Channel) -> Result<(), Fault> {
        let request = channel.requests.fetch_add(1, Ordering::Relaxed) + 1;
        let url = self.channel_url(channel, &request.to_string())?;
        let reason = "MDX_SESSION_DISCONNECT_REASON_DISCONNECTED_BY_USER";
        let form = [("ui", ""), ("TYPE", "terminate"), ("clientDisconnectReason", reason)];
        self.post(url, &form).await.map(drop)
    }
}

async fn read_all(answer: Response, most: usize) -> Result<Vec<u8>> {
    timeout(TIMEOUT, read(answer, most)).await.context("YouTube stopped in the middle of an answer")?
}

async fn read_first(answer: Response) -> Result<(String, String, Vec<Message>)> {
    let mut frames = Frames::default();
    frames.push(&read_all(answer, LONGEST).await?)?;
    let mut messages = Vec::new();
    while let Some(more) = frames.next()? {
        messages.extend(more);
    }
    let named = |name: &str| {
        let message = messages.iter().find(|message| message.name == name);
        message.and_then(|message| message.data.as_str()).map(str::to_owned)
    };
    let (session, group) = (named("c").context("no session")?, named("S").context("no group of the session")?);
    Ok((session, group, messages))
}

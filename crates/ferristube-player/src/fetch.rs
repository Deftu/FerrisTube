use std::error::Error;
use std::fmt::{Display, Formatter, Result as FmtResult};
use std::time::Duration;

use anyhow::{Context, Result, ensure};
use reqwest::header::{CONTENT_RANGE, RANGE, USER_AGENT};
use reqwest::{Client, Response, StatusCode};
use tokio::time::{Instant, timeout};

// googlevideo throttles requests for more than 10 MiB.
pub const LARGEST_PART: u64 = 8 << 20;
const STALL_TIMEOUT: Duration = Duration::from_secs(15);

#[derive(Clone, Debug)]
pub struct Location {
    pub url: String,
    // YouTube ties a URL to the user agent that asked for it.
    pub user_agent: &'static str,
    pub available_at: Option<Instant>,
}

#[derive(Clone, Copy, Debug)]
pub struct StreamRefused(pub StatusCode);

impl Display for StreamRefused {
    fn fmt(&self, f: &mut Formatter<'_>) -> FmtResult {
        write!(f, "YouTube refused the stream (HTTP {})", self.0.as_u16())
    }
}

impl Error for StreamRefused {}

// A range of a stream on its way. Its errors never contain the URL, which is a credential.
pub struct StreamPart {
    response: Response,
    // Of the whole stream.
    pub size: u64,
}

impl StreamPart {
    // `to` is the last byte. Fails with `StreamRefused` if asking again won't help.
    pub async fn open(client: &Client, location: &Location, from: u64, to: u64) -> Result<Self> {
        let request = client
            .get(&location.url)
            .header(USER_AGENT, location.user_agent)
            .header(RANGE, format!("bytes={from}-{to}"));
        let response = timeout(STALL_TIMEOUT, request.send())
            .await
            .context("the server didn't answer")?
            .map_err(reqwest::Error::without_url)?;
        if response.status().is_client_error() {
            return Err(StreamRefused(response.status()).into());
        }
        let (start, size) = response
            .error_for_status_ref()
            .map_err(reqwest::Error::without_url)?
            .headers()
            .get(CONTENT_RANGE)
            .and_then(|value| read_range(value.to_str().ok()?))
            .context("the server ignored the requested range")?;
        ensure!(start == from, "the server sent another part of the stream");
        Ok(Self { response, size })
    }

    pub async fn next(&mut self) -> Result<Option<impl AsRef<[u8]> + use<>>> {
        let bytes = timeout(STALL_TIMEOUT, self.response.chunk()).await.context("the download stalled")?;
        Ok(bytes.map_err(reqwest::Error::without_url)?)
    }
}

// Reads "bytes 0-99/1000".
fn read_range(range: &str) -> Option<(u64, u64)> {
    let (part, size) = range.strip_prefix("bytes ")?.split_once('/')?;
    Some((part.split_once('-')?.0.parse().ok()?, size.parse().ok()?))
}

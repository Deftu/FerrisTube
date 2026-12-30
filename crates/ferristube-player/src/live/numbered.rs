use std::time::Duration;

use anyhow::{Context, Result, bail, ensure};
use reqwest::header::USER_AGENT;
use reqwest::{Client, Method, Response, StatusCode, Url};
use tokio::time::timeout;

use crate::fetch::{Location, StreamRefused};
use crate::live::source::Fetched;
use crate::live::timeline::Timeline;

const ANSWER_TIMEOUT: Duration = Duration::from_secs(6);
const STALL_TIMEOUT: Duration = Duration::from_secs(8);
const LARGEST_SEGMENT: usize = 96 << 20;

pub async fn find_head(client: &Client, location: &Location, timeline: &Timeline) -> Result<()> {
    // Some answers say "server error" and still have the headers.
    let answer = ask(client, location, None, ANSWER_TIMEOUT).await;
    if answer.as_ref().is_ok_and(|answer| note_head(answer, timeline)) {
        return Ok(());
    }
    let answer = ask(client, location, Some(0), ANSWER_TIMEOUT).await?;
    if note_head(&answer, timeline) {
        return Ok(());
    }
    if answer.status().is_client_error() {
        return Err(StreamRefused(answer.status()).into());
    }
    bail!("YouTube didn't say where the live stream is");
}

pub async fn fetch(client: &Client, location: &Location, number: u64, timeline: &Timeline) -> Result<Fetched> {
    // YouTube may hold an answer back until the segment is there.
    let wait =
        if timeline.due(number).is_some() { Duration::from_secs_f64(timeline.segment()) } else { Duration::ZERO };
    let mut response = ask(client, location, Some(number), ANSWER_TIMEOUT + wait).await?;
    note_head(&response, timeline);
    let status = response.status();
    let sent = header(&response, "x-sequence-num");
    let is_missing =
        matches!(status, StatusCode::NOT_FOUND | StatusCode::NO_CONTENT | StatusCode::RANGE_NOT_SATISFIABLE)
            || (status.is_success()
                && (response.content_length() == Some(0) || sent.is_some_and(|sent| sent != number)));
    if is_missing {
        return Ok(Fetched::Missing);
    }
    if status.is_client_error() {
        return Err(StreamRefused(status).into());
    }
    response.error_for_status_ref().map_err(reqwest::Error::without_url)?;
    let data = body(&mut response).await?;
    Ok(if data.is_empty() { Fetched::Missing } else { Fetched::Data(data) })
}

pub async fn body(response: &mut Response) -> Result<Vec<u8>> {
    let size = response.content_length().unwrap_or(0).min(LARGEST_SEGMENT as u64);
    let mut data = Vec::with_capacity(size as usize);
    loop {
        let chunk = timeout(STALL_TIMEOUT, response.chunk()).await.context("the download stalled")?;
        let Some(chunk) = chunk.map_err(reqwest::Error::without_url)? else { return Ok(data) };
        ensure!(data.len() + chunk.len() <= LARGEST_SEGMENT, "the segment is too large");
        data.extend_from_slice(&chunk);
    }
}

async fn ask(client: &Client, location: &Location, number: Option<u64>, patience: Duration) -> Result<Response> {
    let mut url = Url::parse(&location.url).context("YouTube sent a damaged stream address")?;
    if let Some(number) = number {
        url.query_pairs_mut().append_pair("sq", &number.to_string());
    }
    let method = if number.is_some() { Method::GET } else { Method::HEAD };
    let request = client.request(method, url).header(USER_AGENT, location.user_agent).send();
    let response = timeout(patience, request).await.context("the server didn't answer")?;
    Ok(response.map_err(reqwest::Error::without_url)?)
}

fn note_head(response: &Response, timeline: &Timeline) -> bool {
    let Some(number) = header(response, "x-head-seqnum") else { return false };
    let end = header(response, "x-head-time-millis").map(|end| end as f64 / 1000.0);
    timeline.note_head(number, end.filter(|&end| end > 0.0));
    true
}

fn header(response: &Response, name: &str) -> Option<u64> {
    response.headers().get(name)?.to_str().ok()?.trim().parse().ok()
}

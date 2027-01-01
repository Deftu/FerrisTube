use std::time::Duration;

use reqwest::header::{LOCATION, RETRY_AFTER};
use reqwest::redirect::Policy;
use reqwest::{Client, ClientBuilder, Response, StatusCode};
use tokio::time::timeout;
use url::Url;

use crate::problem::{Problem, ProblemKind};

const CONNECT_PATIENCE: Duration = Duration::from_secs(15);
pub const PATIENCE: Duration = Duration::from_secs(30);
// For a whole small file, so that a server can't keep a check going by sending a byte now and then.
const SMALL_FILE_PATIENCE: Duration = Duration::from_secs(60);
const MOST_REDIRECTS: usize = 5;
const PAUSE: Duration = Duration::from_secs(30 * 60);

// Doesn't follow redirects: the newest version is read from one, and the others are checked before they're followed.
// Nothing is unpacked on the way, since sizes and hashes are those of the files themselves.
pub fn client_builder() -> ClientBuilder {
    Client::builder()
        .https_only(true)
        .redirect(Policy::none())
        .referer(false)
        .connect_timeout(CONNECT_PATIENCE)
        .no_gzip()
        .no_brotli()
        .no_deflate()
        .no_zstd()
}

async fn ask(client: &Client, url: Url) -> Result<Response, Problem> {
    let response = timeout(PATIENCE, client.get(url).send()).await.map_err(|_| too_slow())?;
    response.map_err(Problem::network)
}

fn too_slow() -> Problem {
    Problem::new(ProblemKind::NoConnection, "no answer in time")
}

fn refused(response: &Response) -> Problem {
    let status = response.status();
    let mut problem = Problem::new(ProblemKind::Refused, format!("the server answered {status}"));
    if matches!(status, StatusCode::TOO_MANY_REQUESTS | StatusCode::FORBIDDEN) {
        let wanted = response.headers().get(RETRY_AFTER).and_then(|value| value.to_str().ok()?.parse().ok());
        problem.pause = Some(wanted.map_or(PAUSE, Duration::from_secs).max(PAUSE));
    }
    problem
}

fn target(response: &Response) -> Result<Url, Problem> {
    let read = || response.url().join(response.headers().get(LOCATION)?.to_str().ok()?).ok();
    let url = read().ok_or_else(|| Problem::unreadable("a redirect without a target"))?;
    if url.scheme() == "https" { Ok(url) } else { Err(Problem::unreadable("a redirect away from HTTPS")) }
}

// Where a link leads.
pub async fn follow_once(client: &Client, url: Url) -> Result<Url, Problem> {
    let response = ask(client, url).await?;
    match response.status() {
        status if status.is_redirection() => target(&response),
        status if status.is_success() => Err(Problem::unreadable("a page instead of a redirect")),
        _ => Err(refused(&response)),
    }
}

pub async fn open(client: &Client, mut url: Url) -> Result<Response, Problem> {
    for _ in 0..=MOST_REDIRECTS {
        let response = ask(client, url).await?;
        match response.status() {
            StatusCode::OK => return Ok(response),
            status if status.is_redirection() => url = target(&response)?,
            _ => return Err(refused(&response)),
        }
    }
    Err(Problem::unreadable("too many redirects"))
}

pub async fn small_file(client: &Client, url: Url, most: usize) -> Result<Vec<u8>, Problem> {
    let too_large = || Problem::unreadable(format!("a file of more than {most} bytes"));
    let read = async {
        let mut response = open(client, url).await?;
        if response.content_length().is_some_and(|size| size > most as u64) {
            return Err(too_large());
        }
        let mut bytes = Vec::new();
        while let Some(part) = response.chunk().await.map_err(Problem::network)? {
            if bytes.len() + part.len() > most {
                return Err(too_large());
            }
            bytes.extend_from_slice(&part);
        }
        Ok(bytes)
    };
    timeout(SMALL_FILE_PATIENCE, read).await.map_err(|_| too_slow())?
}

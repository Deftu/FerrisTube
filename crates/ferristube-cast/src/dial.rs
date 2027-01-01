use std::net::IpAddr;
use std::str;
use std::time::Duration;

use anyhow::{Result, ensure};
use reqwest::header::CONTENT_TYPE;
use reqwest::redirect::Policy;
use reqwest::{Client, StatusCode};
use roxmltree::Document;
use tokio::time::{Instant, sleep};
use url::{Host, Url};

use crate::body::read;
use crate::lounge::Lounge;
use crate::problem::Problem;
use crate::screen::ScreenId;

const LONGEST: usize = 64 << 10;
const TIMEOUT: Duration = Duration::from_secs(5);
// A TV that was off for long takes its time.
const PATIENCE: Duration = Duration::from_secs(45);
const PAUSE: Duration = Duration::from_secs(2);

// What a TV says about its YouTube app.
pub struct App {
    pub is_running: bool,
    pub screen: Option<ScreenId>,
}

// For devices on the network. It never leaves the one that was asked.
pub fn local_client() -> Result<Client> {
    Ok(Client::builder().no_proxy().redirect(Policy::none()).referer(false).timeout(TIMEOUT).build()?)
}

// A device may only talk about itself. Otherwise it could make this computer ask others.
pub fn is_at(url: &Url, ip: IpAddr) -> bool {
    let is_same = match url.host() {
        Some(Host::Ipv4(host)) => ip == host,
        Some(Host::Ipv6(host)) => ip == host,
        _ => false,
    };
    is_same && url.scheme() == "http"
}

// Nothing if the TV doesn't have it.
pub async fn look(client: &Client, youtube: &Url) -> Result<Option<App>> {
    let response = client.get(youtube.clone()).send().await.map_err(reqwest::Error::without_url)?;
    if response.status() == StatusCode::NOT_FOUND {
        return Ok(None);
    }
    ensure!(response.status().is_success(), "the TV answers with {}", response.status());
    let app = read(response, LONGEST).await?;
    let app = Document::parse(str::from_utf8(&app)?)?;
    let text = |name: &str| app.descendants().find(|node| node.tag_name().name() == name)?.text().map(str::trim);
    Ok(Some(App { is_running: text("state") == Some("running"), screen: text("screenId").and_then(ScreenId::new) }))
}

// Opens YouTube on the TV if it isn't open.
pub async fn open_youtube(client: &Client, lounge: &Lounge, youtube: &Url) -> Result<ScreenId, Problem> {
    let app = look(client, youtube).await.map_err(|error| {
        log::warn!("the TV doesn't answer: {error:#}");
        Problem::NotReached
    })?;
    if let Some(App { is_running: true, screen: Some(screen) }) = app {
        return Ok(screen);
    }
    // The app on the TV tells YouTube this code, and then YouTube says which screen it is.
    let code = format!("{:032x}", rand::random::<u128>());
    let launch = client
        .post(youtube.clone())
        .header(CONTENT_TYPE, "text/plain; charset=\"utf-8\"")
        .body(format!("pairingCode={code}&theme=cl&dialLaunch=watch"));
    match launch.send().await {
        Ok(response) if response.status().is_success() => {}
        Ok(response) => {
            log::warn!("the TV doesn't open YouTube: {}", response.status());
            return Err(Problem::NotOpened);
        }
        Err(error) => {
            log::warn!("the TV doesn't open YouTube: {:#}", error.without_url());
            return Err(Problem::NotReached);
        }
    }
    let until = Instant::now() + PATIENCE;
    while Instant::now() < until {
        sleep(PAUSE).await;
        // Older apps on TVs only do one of the two.
        if let Ok(Some(App { screen: Some(screen), .. })) = look(client, youtube).await {
            return Ok(screen);
        }
        if let Ok(linked) = lounge.screen_of(&code).await {
            return Ok(linked.screen);
        }
    }
    Err(Problem::NotOpened)
}

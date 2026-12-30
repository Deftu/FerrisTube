use std::collections::HashSet;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::str;
use std::time::Duration;

use anyhow::{Context, Result, ensure};
use httparse::{EMPTY_HEADER, Response};
use if_addrs::get_if_addrs;
use reqwest::Client;
use roxmltree::Document;
use tokio::net::UdpSocket;
use tokio::task::{JoinHandle, JoinSet};
use tokio::time::{Instant, sleep, sleep_until};
use url::Url;

use crate::body::read;
use crate::dial::{is_at, local_client, look};
use crate::finder::{Door, Finder, Found, Hear, Sighting};

const GROUP: Ipv4Addr = Ipv4Addr::new(239, 255, 255, 250);
const PORT: u16 = 1900;
const SERVICE: &str = "urn:dial-multiscreen-org:service:dial:1";
// An answer can get lost, so it asks a few times, and then now and then for a TV that has just been turned on.
const FIRST_PAUSES: [Duration; 3] = [Duration::from_millis(500), Duration::from_secs(1), Duration::from_secs(3)];
const PAUSE: Duration = Duration::from_secs(15);
const LONGEST_ANSWER: usize = 2048;
const LONGEST_DESCRIPTION: usize = 64 << 10;
const MAX_TVS: usize = 32;

// Finds TVs that open YouTube by DIAL, as many smart TVs, consoles and boxes do. Only asks, and never says anything
// about this computer.
pub struct Ssdp {
    // From where, and whom. Nothing for every network that this computer is on.
    pub only: Option<(Ipv4Addr, SocketAddr)>,
}

struct Searching(Vec<JoinHandle<()>>);

impl Finder for Ssdp {
    fn search(&self, hear: Hear) -> Result<Box<dyn Send + Sync>> {
        let client = local_client()?;
        let routes = match self.only {
            Some(route) => vec![route],
            None => networks()?.into_iter().map(|from| (from, SocketAddr::from((GROUP, PORT)))).collect(),
        };
        let search = |(from, to)| {
            let (client, hear) = (client.clone(), hear.clone());
            tokio::spawn(async move {
                if let Err(error) = search(from, to, client, hear).await {
                    log::debug!("no search for TVs on one of the networks: {error:#}");
                }
            })
        };
        Ok(Box::new(Searching(routes.into_iter().map(search).collect())))
    }
}

impl Drop for Searching {
    fn drop(&mut self) {
        self.0.iter().for_each(JoinHandle::abort);
    }
}

// Not on the internet, and not this computer itself.
pub fn is_home(ip: &Ipv4Addr) -> bool {
    ip.is_private() || ip.is_link_local()
}

fn networks() -> Result<Vec<Ipv4Addr>> {
    let addresses = get_if_addrs()?.into_iter().filter_map(|network| match network.ip() {
        IpAddr::V4(ip) => Some(ip).filter(is_home),
        IpAddr::V6(_) => None,
    });
    Ok(addresses.collect())
}

async fn search(from: Ipv4Addr, to: SocketAddr, client: Client, hear: Hear) -> Result<()> {
    let socket = UdpSocket::bind((from, 0)).await?;
    let question =
        format!("M-SEARCH * HTTP/1.1\r\nHOST: {to}\r\nMAN: \"ssdp:discover\"\r\nMX: 1\r\nST: {SERVICE}\r\n\r\n");
    let mut pauses = FIRST_PAUSES.into_iter();
    let mut next = Instant::now();
    let mut answer = [0; LONGEST_ANSWER];
    let mut known = HashSet::new();
    let mut looking = JoinSet::new();
    loop {
        tokio::select! {
            () = sleep_until(next) => {
                socket.send_to(question.as_bytes(), to).await?;
                next = Instant::now() + pauses.next().unwrap_or(PAUSE);
            }
            received = socket.recv_from(&mut answer) => {
                // Windows also reports here that nobody listens at an address.
                let Ok((length, sender)) = received else {
                    sleep(Duration::from_millis(100)).await;
                    continue;
                };
                let location = location(&answer[..length]).filter(|url| is_at(url, sender.ip()));
                if let Some(location) = location
                    && known.len() < MAX_TVS
                    && known.insert(location.clone())
                {
                    let client = client.clone();
                    looking.spawn(async move { (describe(&client, &location, sender.ip()).await, location) });
                }
            }
            Some(looked) = looking.join_next() => {
                let Ok((found, location)) = looked else { continue };
                match found {
                    Ok(Some(found)) => hear(Sighting::Found(found)),
                    Ok(None) => {}
                    Err(error) => {
                        log::debug!("a TV didn't say what it is: {error:#}");
                        // Its next answer gets another try.
                        known.remove(&location);
                    }
                }
            }
        }
    }
}

fn location(answer: &[u8]) -> Option<Url> {
    let mut headers = [EMPTY_HEADER; 32];
    let mut response = Response::new(&mut headers);
    response.parse(answer).ok()?;
    let header = |name: &str| {
        let header = response.headers.iter().find(|header| header.name.eq_ignore_ascii_case(name))?;
        str::from_utf8(header.value).ok().map(str::trim)
    };
    (response.code == Some(200) && header("ST") == Some(SERVICE)).then(|| header("LOCATION")?.parse().ok())?
}

// Nothing if it doesn't have YouTube.
async fn describe(client: &Client, location: &Url, ip: IpAddr) -> Result<Option<Found>> {
    let response = client.get(location.clone()).send().await?.error_for_status()?;
    let apps = response.headers().get("application-url").context("it doesn't say where its apps are")?;
    let mut apps: Url = apps.to_str()?.trim().parse()?;
    ensure!(is_at(&apps, ip), "its apps are on another device");
    if !apps.path().ends_with('/') {
        apps.set_path(&format!("{}/", apps.path()));
    }
    let youtube = apps.join("YouTube")?;
    let description = read(response, LONGEST_DESCRIPTION).await?;
    let description = Document::parse(str::from_utf8(&description)?)?;
    let text = |name: &str| {
        let node = description.descendants().find(|node| node.tag_name().name() == name)?;
        node.text().map(str::trim).filter(|text| !text.is_empty()).map(str::to_owned)
    };
    let (name, key) = (text("friendlyName"), text("UDN"));
    let Some(app) = look(client, &youtube).await? else { return Ok(None) };
    Ok(Some(Found {
        key: key.unwrap_or_else(|| location.to_string()),
        name: name.unwrap_or_else(|| "TV".to_owned()),
        door: Door::Dial(youtube),
        screen: app.screen,
    }))
}

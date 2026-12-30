use std::error::Error;
use std::fmt::{Display, Formatter, Result as FmtResult};
use std::io::{Error as IoError, ErrorKind};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use std::sync::Arc;

use anyhow::Result;
use futures::FutureExt;
use reqwest::dns::{Addrs, Name, Resolve, Resolving};
use reqwest::header::{HeaderMap, HeaderName, HeaderValue};
use reqwest::redirect::Policy;
use reqwest::{Client, ClientBuilder, RequestBuilder};
use tokio::net::lookup_host;
use tokio::runtime::Handle;
use tokio::task::JoinSet;
use url::Url;

use crate::bindings::types::{Answer, Method, Refusal, Request, Response, WebProblem};
use crate::cards::invalid;
use crate::limits::{ADDRESS, ANSWER, HEADERS, REDIRECTS, REQUEST_BODY, REQUEST_TIME, REQUESTS, REQUESTS_AT_ONCE};
use crate::rate::Rate;
use crate::shared::Shared;
use crate::site::{Site, is_safe};

// The ones that describe the connection, or that could pass for someone signed in with cookies.
const RESERVED: [&str; 9] =
    ["connection", "content-length", "cookie", "expect", "host", "te", "trailer", "transfer-encoding", "upgrade"];

// An extension's own client, so that it shares no connections with the app. It has no cookies.
#[derive(Clone)]
pub struct Web {
    client: Client,
    sites: Arc<[Site]>,
    runtime: Handle,
}

// Ends the requests when it's dropped.
pub struct Requests {
    web: Web,
    rate: Rate,
    running: JoinSet<()>,
    next: u32,
}

struct PublicOnly;

#[derive(Debug)]
struct LeftTheSite;

impl Web {
    pub fn new(client: ClientBuilder, sites: &[Site], runtime: Handle) -> Result<Self> {
        let sites: Arc<[Site]> = sites.into();
        let allowed = sites.clone();
        let follow = Policy::custom(move |attempt| {
            if attempt.previous().len() > REDIRECTS || !is_allowed(&allowed, attempt.url()) {
                return attempt.error(LeftTheSite);
            }
            attempt.follow()
        });
        let client = client
            .redirect(follow)
            .dns_resolver(PublicOnly)
            .https_only(true)
            .referer(false)
            .timeout(REQUEST_TIME)
            .build()?;
        Ok(Self { client, sites, runtime })
    }

    pub fn requests(&self) -> Requests {
        Requests { web: self.clone(), rate: Rate::new(REQUESTS), running: JoinSet::new(), next: 1 }
    }

    fn build(&self, request: Request) -> Result<RequestBuilder, Refusal> {
        if request.address.len() > ADDRESS || request.body.len() > REQUEST_BODY || request.headers.len() > HEADERS {
            let most = REQUEST_BODY >> 10;
            let limits = format!("{ADDRESS} bytes of address, {HEADERS} headers and {most} KB of body");
            return Err(Refusal::TooBig(format!("a request can have {limits}")));
        }
        let address = Url::parse(&request.address).map_err(|_| invalid("this isn't an address"))?;
        if !is_safe(&address) {
            return Err(invalid("an address has to start with https://, and can't have a port or a password"));
        }
        if !is_allowed(&self.sites, &address) {
            return Err(Refusal::UnknownSite(address.host_str().unwrap_or_default().to_owned()));
        }
        let mut headers = HeaderMap::new();
        for (name, value) in request.headers {
            let name = HeaderName::try_from(name).map_err(|_| invalid("the name of a header is wrong"))?;
            if RESERVED.contains(&name.as_str()) || name.as_str().starts_with("proxy-") {
                return Err(invalid("FerrisTube sets this header itself"));
            }
            headers.append(name, HeaderValue::try_from(value).map_err(|_| invalid("the value of a header is wrong"))?);
        }
        let builder = match request.method {
            Method::Get => self.client.get(address),
            Method::Post => self.client.post(address).body(request.body),
        };
        Ok(builder.headers(headers))
    }
}

impl Requests {
    pub fn send(&mut self, request: Request, shared: &Arc<Shared>) -> Result<u32, Refusal> {
        while self.running.try_join_next().is_some() {}
        let builder = self.web.build(request)?;
        if self.running.len() >= REQUESTS_AT_ONCE || !self.rate.take() {
            return Err(Refusal::TooOften);
        }
        let (number, shared) = (self.next, shared.clone());
        self.next = self.next.wrapping_add(1);
        let answer = async move {
            let outcome = load(builder).await;
            shared.inbox.respond(Response { request: number, outcome });
        };
        self.running.spawn_on(answer, &self.web.runtime);
        Ok(number)
    }
}

async fn load(builder: RequestBuilder) -> Result<Answer, WebProblem> {
    let mut response = builder.send().await.map_err(problem)?;
    let mut body = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(problem)? {
        if body.len() + chunk.len() > ANSWER {
            return Err(WebProblem::TooBig);
        }
        body.extend_from_slice(&chunk);
    }
    Ok(Answer { status: response.status().as_u16(), body })
}

fn problem(error: reqwest::Error) -> WebProblem {
    if error.is_redirect() { WebProblem::LeftTheSite } else { WebProblem::Unreachable }
}

fn is_allowed(sites: &[Site], address: &Url) -> bool {
    is_safe(address) && sites.iter().any(|site| site.is_at(address))
}

// A site's owner decides what its name points to. It must not point into the person's own network.
impl Resolve for PublicOnly {
    fn resolve(&self, name: Name) -> Resolving {
        async move {
            let mut addresses: Vec<_> = lookup_host((name.as_str(), 0)).await?.collect();
            addresses.retain(|address| is_public(address.ip()));
            if addresses.is_empty() {
                return Err(IoError::new(ErrorKind::PermissionDenied, "no public address").into());
            }
            let addresses: Addrs = Box::new(addresses.into_iter());
            Ok(addresses)
        }
        .boxed()
    }
}

fn is_public(address: IpAddr) -> bool {
    match address {
        IpAddr::V4(address) => is_public_v4(address),
        IpAddr::V6(address) => is_public_v6(address),
    }
}

fn is_public_v4(address: Ipv4Addr) -> bool {
    let [first, second, third, _] = address.octets();
    let is_reserved =
        matches!((first, second, third), (0 | 240..=255, ..) | (100, 64..=127, _) | (192, 0, 0) | (198, 18 | 19, _));
    !is_reserved
        && !address.is_private()
        && !address.is_loopback()
        && !address.is_link_local()
        && !address.is_multicast()
        && !address.is_documentation()
}

fn is_public_v6(address: Ipv6Addr) -> bool {
    let parts = address.segments();
    let embedded = |high: u16, low: u16| is_public_v4(Ipv4Addr::from(u32::from(high) << 16 | u32::from(low)));
    match parts {
        // Other ways to write an IPv4 address: mapped, NAT64 and 6to4.
        [0, 0, 0, 0, 0, 0xffff, high, low] | [0x64, 0xff9b, 0, 0, 0, 0, high, low] => embedded(high, low),
        [0x2002, high, low, ..] => embedded(high, low),
        [0x2001, 0xdb8, ..] | [0x2001, 0, ..] => false,
        // The only part of IPv6 that is handed out to the internet.
        [first, ..] => first & 0xe000 == 0x2000,
    }
}

impl Display for LeftTheSite {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> FmtResult {
        formatter.write_str("the site sent the request elsewhere")
    }
}

impl Error for LeftTheSite {}

use std::convert::Infallible;
use std::io::{Error, ErrorKind};
use std::net::{Ipv4Addr, Ipv6Addr, SocketAddr};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use bytes::Bytes;
use futures::future::{Either, pending, select};
use futures::stream::unfold;
use futures::{FutureExt, StreamExt};
use http_body_util::combinators::UnsyncBoxBody;
use http_body_util::{BodyExt, Empty, Full, StreamBody};
use hyper::body::{Body, Frame, Incoming};
use hyper::header::{
    ALLOW, CACHE_CONTROL, CONTENT_SECURITY_POLICY, CONTENT_TYPE, HOST, HeaderName, HeaderValue, REFERRER_POLICY,
    X_CONTENT_TYPE_OPTIONS,
};
use hyper::server::conn::http1;
use hyper::service::service_fn;
use hyper::{Method, Request, Response, StatusCode};
use hyper_util::rt::{TokioIo, TokioTimer};
use serde::Serialize;
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::{OwnedSemaphorePermit, Semaphore, watch};
use tokio::task::{AbortHandle, JoinSet, spawn};
use tokio::time::sleep;

use crate::key::letters;
use crate::look::Look;
use crate::playing::{Picture, Playing};

const PAGE: &str = include_str!("../assets/page.html");
const NONCE: &str = "{{nonce}}";
const CROSS_ORIGIN_RESOURCE_POLICY: HeaderName = HeaderName::from_static("cross-origin-resource-policy");

const MAX_CONNECTIONS: usize = 24;
// Each one stays open. OBS has one for every scene that the overlay is in.
const MAX_LISTENERS: usize = 16;
// For everything but those.
const LONGEST: Duration = Duration::from_secs(10);
const LONGEST_HEADERS: Duration = Duration::from_secs(5);
const MAX_HEADERS: usize = 64;
const MAX_REQUEST: usize = 8 << 10;
// After an error that isn't about one connection.
const BREATHER: Duration = Duration::from_millis(200);
const PORTS_TO_TRY: u16 = 50;
const TRIES: usize = 3;

type Answer = Response<UnsyncBoxBody<Bytes, Infallible>>;

#[derive(Debug)]
pub enum StartError {
    // Another program has the port, or the system keeps it.
    Taken,
    Other(Error),
}

// Runs until it's dropped. Everyone who is connected is cut off then.
pub struct Server {
    port: u16,
    state: watch::Sender<State>,
    task: AbortHandle,
}

#[derive(Clone)]
struct State {
    look: Look,
    playing: Option<Playing>,
    picture: Option<Picture>,
}

#[derive(Serialize)]
struct News<'a> {
    look: Look,
    playing: Option<&'a Playing>,
    // The number of the picture, for its address.
    picture: Option<u64>,
}

struct Shared {
    key: Arc<str>,
    hosts: [String; 2],
    state: watch::Receiver<State>,
    listeners: Arc<Semaphore>,
}

impl Server {
    // Only programs on this computer can reach it. Call it on tokio.
    pub async fn start(port: u16, key: Arc<str>, look: Look) -> Result<Self, StartError> {
        let first = bind_soon(SocketAddr::from((Ipv4Addr::LOCALHOST, port))).await?;
        // Not every computer has it, and OBS gets the other address.
        let second = bind(SocketAddr::from((Ipv6Addr::LOCALHOST, port))).await.ok();
        let (state, received) = watch::channel(State { look, playing: None, picture: None });
        let shared = Arc::new(Shared {
            key,
            hosts: [format!("127.0.0.1:{port}"), format!("[::1]:{port}")],
            state: received,
            listeners: Arc::new(Semaphore::new(MAX_LISTENERS)),
        });
        let task = spawn(accept_all(first, second, shared)).abort_handle();
        Ok(Self { port, state, task })
    }

    pub fn port(&self) -> u16 {
        self.port
    }

    pub fn show_look(&self, look: Look) {
        self.state.send_if_modified(|state| {
            let is_new = state.look != look;
            state.look = look;
            is_new
        });
    }

    // Nothing takes it off the screen, with its picture.
    pub fn show(&self, playing: Option<Playing>) {
        self.state.send_if_modified(|state| {
            let is_new = state.playing != playing;
            if playing.is_none() {
                state.picture = None;
            }
            state.playing = playing;
            is_new
        });
    }

    pub fn show_picture(&self, picture: Option<Picture>) {
        self.state.send_if_modified(|state| {
            let is_new = state.picture != picture;
            state.picture = picture;
            is_new
        });
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        self.task.abort();
    }
}

async fn bind(address: SocketAddr) -> Result<TcpListener, StartError> {
    TcpListener::bind(address).await.map_err(|error| match error.kind() {
        ErrorKind::AddrInUse | ErrorKind::PermissionDenied => StartError::Taken,
        _ => StartError::Other(error),
    })
}

// The server that had the port a moment ago may still be closing.
async fn bind_soon(address: SocketAddr) -> Result<TcpListener, StartError> {
    for _ in 0..TRIES {
        match bind(address).await {
            Err(StartError::Taken) => sleep(BREATHER).await,
            bound => return bound,
        }
    }
    bind(address).await
}

// The next one after `port` that nobody uses.
pub async fn free_port(port: u16) -> Option<u16> {
    for port in (1..=PORTS_TO_TRY).filter_map(|step| port.checked_add(step)) {
        if bind(SocketAddr::from((Ipv4Addr::LOCALHOST, port))).await.is_ok() {
            return Some(port);
        }
    }
    None
}

async fn accept_all(first: TcpListener, second: Option<TcpListener>, shared: Arc<Shared>) {
    let places = Arc::new(Semaphore::new(MAX_CONNECTIONS));
    // Dropping this ends them all.
    let mut connections = JoinSet::new();
    loop {
        let from_second = match &second {
            Some(second) => second.accept().left_future(),
            None => pending().right_future(),
        };
        let accepted = select(Box::pin(first.accept()), Box::pin(from_second)).await;
        let (Either::Left((accepted, _)) | Either::Right((accepted, _))) = accepted;
        while connections.try_join_next().is_some() {}
        match accepted {
            // One too many is hung up on right away.
            Ok((stream, _)) => {
                if let Ok(place) = places.clone().try_acquire_owned() {
                    connections.spawn(serve(stream, place, shared.clone()));
                }
            }
            Err(error) => {
                log::debug!("a connection to the overlay failed: {error}");
                sleep(BREATHER).await;
            }
        }
    }
}

async fn serve(stream: TcpStream, _place: OwnedSemaphorePermit, shared: Arc<Shared>) {
    let is_listening = Arc::new(AtomicBool::new(false));
    let service = service_fn({
        let is_listening = is_listening.clone();
        move |request| {
            let answer = shared.answer(&request, &is_listening);
            async move { Ok::<_, Infallible>(answer) }
        }
    });
    let connection = http1::Builder::new()
        .timer(TokioTimer::new())
        .header_read_timeout(LONGEST_HEADERS)
        .max_headers(MAX_HEADERS)
        .max_buf_size(MAX_REQUEST)
        .keep_alive(false)
        .serve_connection(TokioIo::new(stream), service);
    let limit = Box::pin(sleep(LONGEST));
    if let Either::Right((_, connection)) = select(connection, limit).await
        && is_listening.load(Ordering::Relaxed)
    {
        // It ends when the other side hangs up.
        let _ = connection.await;
    }
}

impl Shared {
    fn answer(&self, request: &Request<Incoming>, is_listening: &AtomicBool) -> Answer {
        if !self.is_for_us(request) {
            return refusal(StatusCode::NOT_FOUND);
        }
        let Some(path) = self.path(request.uri().path()) else { return refusal(StatusCode::NOT_FOUND) };
        if request.method() != Method::GET {
            let mut answer = refusal(StatusCode::METHOD_NOT_ALLOWED);
            answer.headers_mut().insert(ALLOW, HeaderValue::from_static("GET"));
            return answer;
        }
        if !request.body().is_end_stream() {
            return refusal(StatusCode::PAYLOAD_TOO_LARGE);
        }
        match path {
            "" => page(),
            "events" => match self.listeners.clone().try_acquire_owned() {
                Ok(place) => {
                    is_listening.store(true, Ordering::Relaxed);
                    events(self.state.clone(), place)
                }
                Err(_) => refusal(StatusCode::SERVICE_UNAVAILABLE),
            },
            "picture" => {
                let picture = self.state.borrow().picture.clone();
                picture.map_or_else(
                    || refusal(StatusCode::NOT_FOUND),
                    |picture| {
                        let body = Full::new(picture.bytes()).boxed_unsync();
                        respond(StatusCode::OK, HeaderValue::from_static(picture.kind()), body)
                    },
                )
            }
            _ => refusal(StatusCode::NOT_FOUND),
        }
    }

    // A website can give its own name this computer's address, but it can't change what the browser calls it.
    fn is_for_us(&self, request: &Request<Incoming>) -> bool {
        let mut hosts = request.headers().get_all(HOST).iter();
        let (Some(host), None) = (hosts.next(), hosts.next()) else { return false };
        request.uri().authority().is_none() && self.hosts.iter().any(|own| host.as_bytes() == own.as_bytes())
    }

    // What follows the key. Nothing if the key isn't right.
    fn path<'a>(&self, path: &'a str) -> Option<&'a str> {
        let (key, rest) = path.strip_prefix('/')?.split_once('/')?;
        is_same(key.as_bytes(), self.key.as_bytes()).then_some(rest)
    }
}

// Takes as long for a key that is almost right as for any other.
fn is_same(one: &[u8], other: &[u8]) -> bool {
    one.len() == other.len() && one.iter().zip(other).fold(0, |different, (a, b)| different | (a ^ b)) == 0
}

fn respond(status: StatusCode, kind: HeaderValue, body: UnsyncBoxBody<Bytes, Infallible>) -> Answer {
    let mut answer = Response::new(body);
    *answer.status_mut() = status;
    let headers = answer.headers_mut();
    headers.insert(CONTENT_TYPE, kind);
    headers.insert(CACHE_CONTROL, HeaderValue::from_static("no-store"));
    headers.insert(X_CONTENT_TYPE_OPTIONS, HeaderValue::from_static("nosniff"));
    headers.insert(REFERRER_POLICY, HeaderValue::from_static("no-referrer"));
    headers.insert(CROSS_ORIGIN_RESOURCE_POLICY, HeaderValue::from_static("same-origin"));
    headers.insert(CONTENT_SECURITY_POLICY, HeaderValue::from_static("default-src 'none'; frame-ancestors 'none'"));
    answer
}

fn refusal(status: StatusCode) -> Answer {
    respond(status, HeaderValue::from_static("text/plain"), Empty::new().boxed_unsync())
}

fn page() -> Answer {
    let nonce = letters(24);
    let page = PAGE.replace(NONCE, &nonce);
    let body = Full::new(Bytes::from(page)).boxed_unsync();
    let mut answer = respond(StatusCode::OK, HeaderValue::from_static("text/html; charset=utf-8"), body);
    let policy = format!(
        "default-src 'none'; script-src 'nonce-{nonce}'; style-src 'nonce-{nonce}'; img-src 'self'; \
         connect-src 'self'; base-uri 'none'; form-action 'none'; frame-ancestors 'none'"
    );
    if let Ok(policy) = HeaderValue::from_str(&policy) {
        answer.headers_mut().insert(CONTENT_SECURITY_POLICY, policy);
    }
    answer
}

fn events(state: watch::Receiver<State>, place: OwnedSemaphorePermit) -> Answer {
    let first = (state, place, true);
    let news = unfold(first, |(mut state, place, is_first)| async move {
        if !is_first {
            // Fails once the server is gone.
            state.changed().await.ok()?;
        }
        let news = event(&state.borrow_and_update());
        Some((news, (state, place, false)))
    });
    let body = StreamBody::new(news.map(|news| Ok(Frame::data(news))));
    respond(StatusCode::OK, HeaderValue::from_static("text/event-stream"), body.boxed_unsync())
}

fn event(state: &State) -> Bytes {
    let State { look, playing, picture } = state;
    let picture = picture.as_ref().filter(|_| look.has_picture).map(|picture| picture.number);
    let news = News { look: *look, playing: playing.as_ref(), picture };
    // Neither JSON nor anything in it has a line break of its own.
    match serde_json::to_string(&news) {
        Ok(news) => format!("data: {news}\n\n").into(),
        Err(error) => {
            log::warn!("the overlay got nothing: {error}");
            Bytes::from_static(b": \n\n")
        }
    }
}

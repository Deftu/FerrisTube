use std::sync::Arc;

use anyhow::Result;
use ferristube_link::Store;
use reqwest::Client;
use tokio::sync::mpsc::{Receiver, UnboundedSender, channel, unbounded_channel};
use tokio::sync::oneshot;
use tokio::task::spawn_blocking;
use url::Url;

use crate::code::TvCode;
use crate::command::Command;
use crate::dial::local_client;
use crate::engine::{Engine, Request};
use crate::finder::Finder;
use crate::lounge::Lounge;
use crate::problem::Problem;
use crate::store::{load, save};
use crate::tv::{Connection, Tv, TvId};

const MAX_EVENTS: usize = 64;

pub struct Settings {
    // What a TV shows while this app is connected.
    pub name: String,
    // Never signed in.
    pub client: Client,
    // Where YouTube passes the messages on.
    pub lounge: Url,
    pub finders: Vec<Arc<dyn Finder>>,
}

#[derive(Clone, Debug)]
pub enum Event {
    // The linked ones first, then the ones that were found. Whenever something about one changes.
    Tvs(Arc<[Tv]>),
    Linked(TvId),
    NotLinked(Problem),
    // A change to the linked TVs is lost when the app is closed.
    NotSaved,
    Connection(Arc<Connection>),
    // Without a problem, the person ended it.
    Ended { tv: Tv, problem: Option<Problem> },
}

// Plays videos in the YouTube app of a TV. Does nothing until it's asked to, and controls one TV at a time.
pub struct Cast {
    requests: UnboundedSender<Request>,
}

// The network is searched for TVs until this is dropped.
pub struct Search(UnboundedSender<Request>);

impl Cast {
    // Has to run on tokio. Fails if the list of linked TVs can't be read, which `reset` solves.
    pub async fn start(store: Arc<dyn Store>, settings: Settings) -> Result<(Self, Receiver<Event>)> {
        let from = store.clone();
        let saved = spawn_blocking(move || load(&*from)).await??;
        let (requests, request_receiver) = unbounded_channel();
        let (events, event_receiver) = channel(MAX_EVENTS);
        let lounge = Arc::new(Lounge::new(settings.client, settings.lounge, settings.name));
        let engine = Engine::new(store, saved, lounge, local_client()?, settings.finders, events);
        tokio::spawn(engine.run(request_receiver));
        Ok((Self { requests }, event_receiver))
    }

    // Forgets all TVs.
    pub fn reset(store: &dyn Store) -> Result<()> {
        save(store, Vec::new())
    }

    pub fn search(&self) -> Search {
        self.request(Request::StartSearch);
        Search(self.requests.clone())
    }

    pub fn link(&self, code: TvCode) {
        self.request(Request::Link(code));
    }

    // Does nothing for one that isn't linked.
    pub fn rename(&self, tv: TvId, name: String) {
        self.request(Request::Rename(tv, name));
    }

    pub fn remove(&self, tv: TvId) {
        self.request(Request::Remove(tv));
    }

    // Leaves the one before, which plays on.
    pub fn connect(&self, tv: TvId) {
        self.request(Request::Connect(tv));
    }

    // For the TV that is connected or being connected. Until then the command waits.
    pub fn command(&self, command: Command) {
        self.request(Request::Command(command));
    }

    // Lets go of the TV for as long as nobody looks at what it does, after the commands that are on their way. It plays
    // on. One that is only being opened isn't let go.
    pub fn rest(&self) {
        self.request(Request::Rest);
    }

    // Is there again after `rest`, without opening YouTube on a TV where it was closed meanwhile.
    pub fn wake(&self) {
        self.request(Request::Wake);
    }

    // After the commands that are on their way.
    pub fn disconnect(&self) {
        self.request(Request::Disconnect);
    }

    // The TV plays on.
    pub async fn close(self) {
        let (closed, is_closed) = oneshot::channel();
        self.request(Request::Close(closed));
        let _ = is_closed.await;
    }

    fn request(&self, request: Request) {
        if self.requests.send(request).is_err() {
            log::warn!("nobody controls the TVs any more");
        }
    }
}

impl Drop for Search {
    fn drop(&mut self) {
        let _ = self.0.send(Request::StopSearch);
    }
}

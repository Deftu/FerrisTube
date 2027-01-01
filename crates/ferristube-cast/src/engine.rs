use std::future::pending;
use std::mem::take;
use std::sync::Arc;

use ferristube_link::{Store, clean_name};
use reqwest::Client;
use tokio::sync::mpsc::{Receiver, Sender, UnboundedReceiver, channel};
use tokio::sync::oneshot;
use tokio::task::{JoinHandle, JoinSet, spawn_blocking};

use crate::cast::Event;
use crate::code::TvCode;
use crate::command::Command;
use crate::finder::{Door, Finder, Found, Hear, Sighting};
use crate::lounge::{Fault, LinkedScreen, Lounge};
use crate::problem::Problem;
use crate::screen::ScreenId;
use crate::session::{Aim, Session, Update, commands};
use crate::store::{SavedTv, save};
use crate::tv::{Connection, Tv, TvId};

pub const MAX_LINKED: usize = 16;
const MAX_FOUND: usize = 32;
const MAX_SIGHTINGS: usize = 64;
const MAX_UPDATES: usize = 16;

pub enum Request {
    StartSearch,
    StopSearch,
    Link(TvCode),
    Rename(TvId, String),
    Remove(TvId),
    Connect(TvId),
    Command(Command),
    Rest,
    Wake,
    Disconnect,
    Close(oneshot::Sender<()>),
}

struct Running {
    tv: Tv,
    // Nothing until a TV that was found has said it.
    screen: Option<ScreenId>,
    // Dropping it ends the session.
    commands: Sender<Command>,
    updates: Receiver<Update>,
}

pub struct Engine {
    store: Arc<dyn Store>,
    linked: Vec<SavedTv>,
    lounge: Arc<Lounge>,
    local: Client,
    finders: Vec<Arc<dyn Finder>>,
    events: Sender<Event>,
    searches: usize,
    // What looks for TVs as long as it exists.
    search: Vec<Box<dyn Send + Sync>>,
    sightings: (Sender<Sighting>, Receiver<Sighting>),
    found: Vec<Found>,
    // By the search before this one. Somebody can still press one of them.
    found_before: Vec<Found>,
    running: Option<Running>,
    // The one that `Wake` is for.
    resting: Option<(Tv, ScreenId)>,
    // Sessions say goodbye before they end.
    sessions: JoinSet<()>,
    linking: Option<JoinHandle<Result<LinkedScreen, Problem>>>,
    told: Option<Arc<[Tv]>>,
}

impl Engine {
    pub fn new(
        store: Arc<dyn Store>,
        linked: Vec<SavedTv>,
        lounge: Arc<Lounge>,
        local: Client,
        finders: Vec<Arc<dyn Finder>>,
        events: Sender<Event>,
    ) -> Self {
        Self {
            store,
            linked,
            lounge,
            local,
            finders,
            events,
            searches: 0,
            search: Vec::new(),
            sightings: channel(MAX_SIGHTINGS),
            found: Vec::new(),
            found_before: Vec::new(),
            running: None,
            resting: None,
            sessions: JoinSet::new(),
            linking: None,
            told: None,
        }
    }

    pub async fn run(mut self, mut requests: UnboundedReceiver<Request>) {
        self.tell().await;
        loop {
            tokio::select! {
                request = requests.recv() => match request {
                    Some(Request::Close(closed)) => {
                        self.leave().await;
                        let _ = closed.send(());
                        return;
                    }
                    Some(request) => self.carry_out(request).await,
                    None => return self.leave().await,
                },
                Some(sighting) = self.sightings.1.recv() => self.sight(sighting),
                update = next_update(&mut self.running) => self.on_update(update).await,
                linked = next_link(&mut self.linking) => self.on_linked(linked).await,
                Some(_) = self.sessions.join_next() => {}
            }
            self.tell().await;
        }
    }

    async fn leave(&mut self) {
        self.search.clear();
        self.running = None;
        while self.sessions.join_next().await.is_some() {}
    }

    async fn send(&self, event: Event) {
        let _ = self.events.send(event).await;
    }

    async fn tell(&mut self) {
        let tvs = self.tvs();
        if self.told.as_deref() != Some(&tvs) {
            let tvs: Arc<[Tv]> = tvs.into();
            self.told = Some(tvs.clone());
            self.send(Event::Tvs(tvs)).await;
        }
    }

    fn tvs(&self) -> Vec<Tv> {
        let is_linked =
            |found: &Found| found.screen.as_ref().is_some_and(|it| self.linked.iter().any(|tv| tv.screen == *it));
        // A TV with Google TV can be found in both ways.
        let chromecasts = self.found.iter().filter(|found| matches!(found.door, Door::Chromecast(_)));
        let is_double = |found: &Found| {
            matches!(found.door, Door::Dial(_)) && chromecasts.clone().any(|other| other.door.ip() == found.door.ip())
        };
        let found = self.found.iter().filter(|found| !is_linked(found) && !is_double(found));
        let mut tvs: Vec<_> = self.linked.iter().map(linked_tv).chain(found.map(found_tv)).collect();
        if let Some(current) = self.current()
            && !tvs.iter().any(|tv| tv.id == current.id)
        {
            tvs.push(current.clone());
        }
        tvs
    }

    // The one that is controlled from here, also while it rests.
    fn current(&self) -> Option<&Tv> {
        let running = self.running.as_ref().map(|running| &running.tv);
        running.or_else(|| self.resting.as_ref().map(|(tv, _)| tv))
    }

    async fn carry_out(&mut self, request: Request) {
        match request {
            Request::StartSearch => {
                self.searches += 1;
                if self.searches == 1 {
                    self.start_search();
                }
            }
            Request::StopSearch => {
                self.searches = self.searches.saturating_sub(1);
                if self.searches == 0 {
                    self.search.clear();
                }
            }
            Request::Link(code) => {
                if self.linked.len() >= MAX_LINKED {
                    return self.send(Event::NotLinked(Problem::TooMany)).await;
                }
                if let Some(earlier) = self.linking.take() {
                    earlier.abort();
                }
                let lounge = self.lounge.clone();
                self.linking = Some(tokio::spawn(async move {
                    lounge.screen_of(code.digits()).await.map_err(|fault| match fault {
                        Fault::Broken(error) => {
                            log::warn!("the TV wasn't linked: {error:#}");
                            Problem::Offline
                        }
                        Fault::Refused(status) => {
                            log::warn!("the TV wasn't linked: {status}");
                            Problem::Refused
                        }
                        Fault::Expired | Fault::Unbound => Problem::WrongCode,
                    })
                }));
            }
            Request::Rename(id, name) => {
                let name = name.trim();
                let tv = self.linked.iter_mut().find(|tv| TvId::linked(&tv.screen) == id);
                if let Some(tv) = tv.filter(|tv| !name.is_empty() && tv.name != name) {
                    tv.name = clean_name(name);
                    let running = self.running.as_mut().map(|running| &mut running.tv);
                    let current = running.or_else(|| self.resting.as_mut().map(|(tv, _)| tv));
                    if let Some(current) = current.filter(|current| current.id == id) {
                        current.name = tv.name.as_str().into();
                    }
                    self.save().await;
                }
            }
            Request::Remove(id) => {
                let count = self.linked.len();
                self.linked.retain(|tv| TvId::linked(&tv.screen) != id);
                if self.linked.len() < count {
                    if self.current().is_some_and(|current| current.id == id) {
                        self.end(None).await;
                    }
                    self.save().await;
                }
            }
            Request::Connect(id) => self.connect(id).await,
            Request::Command(command) => {
                if let Some(running) = &self.running
                    && running.commands.try_send(command).is_err()
                {
                    log::warn!("a command to the TV got lost");
                }
            }
            Request::Rest => {
                if let Some(Running { tv, screen: Some(screen), .. }) =
                    self.running.take_if(|running| running.screen.is_some())
                {
                    self.resting = Some((tv, screen));
                }
            }
            Request::Wake => {
                if let Some((tv, screen)) = self.resting.take() {
                    self.begin(tv, Aim::Again(screen));
                }
            }
            Request::Disconnect => self.end(None).await,
            Request::Close(_) => {}
        }
    }

    fn start_search(&mut self) {
        self.found_before = take(&mut self.found);
        // Nothing of an earlier search belongs to this one.
        self.sightings = channel(MAX_SIGHTINGS);
        let heard = self.sightings.0.clone();
        let hear: Hear = Arc::new(move |sighting| {
            let _ = heard.try_send(sighting);
        });
        for finder in &self.finders {
            match finder.search(hear.clone()) {
                Ok(search) => self.search.push(search),
                Err(error) => log::warn!("one way to find TVs doesn't work here: {error:#}"),
            }
        }
    }

    fn sight(&mut self, sighting: Sighting) {
        match sighting {
            Sighting::Found(found) => {
                let found = Found { name: clean_name(&found.name), ..found };
                match self.found.iter().position(|known| known.key == found.key) {
                    Some(place) => self.found[place] = found,
                    None if self.found.len() < MAX_FOUND => self.found.push(found),
                    None => {}
                }
            }
            Sighting::Gone(key) => self.found.retain(|found| found.key != key),
        }
    }

    async fn connect(&mut self, id: TvId) {
        if self.running.as_ref().is_some_and(|running| running.tv.id == id) {
            return;
        }
        let linked = self.linked.iter().find(|tv| TvId::linked(&tv.screen) == id);
        let found = self.found.iter().chain(&self.found_before).find(|found| TvId::found(&found.key) == id);
        let (tv, aim) = match (linked, found) {
            (Some(linked), _) => (linked_tv(linked), Aim::Screen(linked.screen.clone())),
            (None, Some(found)) => (found_tv(found), Aim::Door(found.door.clone())),
            (None, None) => return,
        };
        self.end(None).await;
        self.begin(tv, aim);
    }

    fn begin(&mut self, tv: Tv, aim: Aim) {
        let way = match &aim {
            Aim::Screen(_) => "linked before",
            Aim::Again(_) => "connected before",
            Aim::Door(Door::Chromecast(_)) => "found as a Chromecast",
            Aim::Door(Door::Dial(_)) => "found with DIAL",
        };
        log::info!("connecting to a TV, {way}");
        let screen = match &aim {
            Aim::Screen(screen) | Aim::Again(screen) => Some(screen.clone()),
            Aim::Door(_) => None,
        };
        let (commands, command_receiver) = commands();
        let (update_sender, updates) = channel(MAX_UPDATES);
        let session = Session::new(self.lounge.clone(), self.local.clone(), command_receiver, update_sender);
        self.sessions.spawn(session.run(aim));
        self.running = Some(Running { tv, screen, commands, updates });
    }

    async fn end(&mut self, problem: Option<Problem>) {
        let running = self.running.take().map(|running| running.tv);
        let resting = self.resting.take().map(|(tv, _)| tv);
        if let Some(tv) = running.or(resting) {
            match problem {
                Some(problem) => log::info!("the connection to the TV ended: {problem:?}"),
                None => log::info!("the connection to the TV ended"),
            }
            self.send(Event::Ended { tv, problem }).await;
        }
    }

    async fn on_update(&mut self, update: Option<Update>) {
        match update {
            Some(Update::Screen(screen)) => {
                if let Some(running) = &mut self.running {
                    running.screen = Some(screen);
                }
            }
            Some(Update::Now { stage, playback, has_answered, queue, has_volume, can_skip_ad }) => {
                let Some(running) = &self.running else { return };
                let tv = running.tv.clone();
                let connection = Connection { tv, stage, playback, has_answered, queue, has_volume, can_skip_ad };
                self.send(Event::Connection(Arc::new(connection))).await;
            }
            Some(Update::Ended(problem)) => self.end(problem).await,
            None => self.end(Some(Problem::Lost)).await,
        }
    }

    async fn on_linked(&mut self, linked: Result<LinkedScreen, Problem>) {
        self.linking = None;
        let LinkedScreen { screen, name } = match linked {
            Ok(linked) => linked,
            Err(problem) => return self.send(Event::NotLinked(problem)).await,
        };
        log::info!("a TV was linked");
        let id = TvId::linked(&screen);
        // It keeps the name that the person gave it.
        if !self.linked.iter().any(|tv| tv.screen == screen) {
            let name = if name.trim().is_empty() { "TV".to_owned() } else { clean_name(&name) };
            self.linked.push(SavedTv { screen, name });
            self.save().await;
        }
        self.tell().await;
        self.send(Event::Linked(id)).await;
    }

    async fn save(&self) {
        let (store, tvs) = (self.store.clone(), self.linked.clone());
        let saved = spawn_blocking(move || save(&*store, tvs)).await;
        if let Ok(Err(error)) = &saved {
            log::error!("the linked TVs weren't saved: {error:#}");
        }
        if !matches!(saved, Ok(Ok(()))) {
            self.send(Event::NotSaved).await;
        }
    }
}

fn linked_tv(tv: &SavedTv) -> Tv {
    Tv { id: TvId::linked(&tv.screen), name: tv.name.as_str().into(), is_linked: true }
}

fn found_tv(found: &Found) -> Tv {
    Tv { id: TvId::found(&found.key), name: found.name.as_str().into(), is_linked: false }
}

async fn next_update(running: &mut Option<Running>) -> Option<Update> {
    match running {
        Some(running) => running.updates.recv().await,
        None => pending().await,
    }
}

async fn next_link(linking: &mut Option<JoinHandle<Result<LinkedScreen, Problem>>>) -> Result<LinkedScreen, Problem> {
    match linking {
        Some(linking) => linking.await.unwrap_or(Err(Problem::Offline)),
        None => pending().await,
    }
}

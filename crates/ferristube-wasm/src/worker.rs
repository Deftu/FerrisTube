use std::collections::VecDeque;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Instant;

use anyhow::Result;
use reqwest::ClientBuilder;
use tokio::runtime::Handle;

use crate::engine::{Engine, Prepared};
use crate::guest::Guest;
use crate::inbox::{Job, Question};
use crate::limits::{FAILURES, FAILURES_WITHIN, FIRST_PAUSE, REST};
use crate::package::Package;
use crate::shared::{Shared, Status};
use crate::state::State;
use crate::trouble::{Halt, Trouble};
use crate::web::Web;

// The thread of one extension.
pub struct Worker {
    pub engine: Arc<Engine>,
    pub package: Package,
    pub client: fn() -> ClientBuilder,
    pub runtime: Handle,
    pub shared: Arc<Shared>,
}

impl Worker {
    pub fn run(self) {
        match self.prepare() {
            Ok((prepared, web)) => {
                self.shared.is_compiled.store(true, Ordering::Release);
                self.keep_alive(&prepared, web.as_ref());
            }
            Err(error) => {
                log::warn!("the extension {} can't start: {error:#}", self.package.manifest.id);
                self.shared.write_log(format!("Not started: {error:#}"));
                self.shared.restart(Status::Off(Trouble::Unusable));
            }
        }
        self.shared.save_store();
    }

    fn prepare(&self) -> Result<(Prepared, Option<Web>)> {
        let prepared = self.engine.prepare(&self.package)?;
        let sites = &self.package.manifest.permissions.sites;
        if sites.is_empty() {
            return Ok((prepared, None));
        }
        Ok((prepared, Some(Web::new((self.client)(), sites, self.runtime.clone())?)))
    }

    fn keep_alive(&self, prepared: &Prepared, web: Option<&Web>) {
        let mut failures = VecDeque::new();
        let mut pause = FIRST_PAUSE;
        while let Err(Halt::Trouble(trouble)) = self.live(prepared, web) {
            failures.retain(|failure: &Instant| failure.elapsed() < FAILURES_WITHIN);
            failures.push_back(Instant::now());
            self.shared.inbox.clear();
            log::warn!("the extension {} was stopped: {trouble}", self.package.manifest.id);
            if failures.len() >= FAILURES {
                log::warn!("the extension {} stays off", self.package.manifest.id);
                self.shared.restart(Status::Off(trouble));
                return;
            }
            self.shared.restart(Status::Starting);
            self.shared.inbox.rest(pause);
            pause *= 2;
        }
    }

    // From the start to a failure, or until it's stopped.
    fn live(&self, prepared: &Prepared, web: Option<&Web>) -> Result<(), Halt> {
        if self.shared.inbox.is_stopping() {
            return Err(Halt::Stopped);
        }
        let slots = self.package.manifest.permissions.slots.clone();
        let state = State::new(self.shared.clone(), slots, prepared.has_picture_hooks, web.map(Web::requests));
        let mut guest = Guest::start(&self.engine, prepared, state)?;
        log::info!("the extension {} {} runs", self.package.manifest.id, self.package.manifest.version);
        self.shared.shown.send_modify(|shown| shown.status = Status::Running);
        if self.shared.playing.lock().now.is_some() && self.package.manifest.permissions.playing {
            self.shared.inbox.change_playing();
        }
        loop {
            let due = self.shared.store.lock().due();
            let job = self.shared.inbox.next(due);
            let start = Instant::now();
            match job {
                Job::Tell(event) => guest.tell(&event)?,
                Job::Answer(Question::BeforePlay(upcoming, answer)) => {
                    // Fails if nobody waits any more.
                    let _ = answer.send(guest.before_play(&upcoming)?);
                }
                Job::Answer(Question::LookAt(place, items, answer)) => {
                    let _ = answer.send(guest.look_at(place, &items)?);
                }
                Job::See(picture) => {
                    guest.see(&picture)?;
                    self.shared.inbox.give_back(picture.pixels);
                }
                Job::Idle => {}
                Job::Stop => return Err(Halt::Stopped),
            }
            self.shared.inbox.rest(start.elapsed() * REST);
            if due.is_some_and(|due| due <= Instant::now()) {
                self.shared.save_store();
            }
        }
    }
}

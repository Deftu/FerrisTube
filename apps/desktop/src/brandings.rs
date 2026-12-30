use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::{Rc, Weak};
use std::sync::Arc;
use std::time::{Duration, Instant};

use anyhow::Result;
use ferristube_extension::Branding;
use ferristube_tidy::Part;
use gpui::prelude::*;
use gpui::{App, Entity, ImageSource, SharedString};

use crate::backend::Backend;
use crate::extensions::{Active, Extensions, hides};

const MAX_KNOWN: usize = 1024;
// While someone scrolls fast, the videos that are long gone don't have to be asked for.
const MAX_WANTED: usize = 64;
const MAX_AT_ONCE: usize = 8;
const RETRY_AFTER: Duration = Duration::from_secs(60);

// Another title or thumbnail for a video, ready to draw. Nothing keeps YouTube's own.
pub struct Branded {
    pub title: Option<SharedString>,
    pub thumbnail: Option<ImageSource>,
    pub frame: Option<ImageSource>,
}

impl Branded {
    // Nothing if the video's own stays.
    pub fn picture(&self, is_live: bool, cx: &App) -> Option<ImageSource> {
        if hides(Part::Thumbnails, cx) {
            return None;
        }
        // Live streams have no frames yet.
        let can_have_frame = !is_live && cx.global::<Extensions>().tidy().frame.is_none();
        self.thumbnail.clone().or_else(|| self.frame.clone().filter(|_| can_have_frame))
    }
}

// Notifies when more is known.
pub struct BrandingChanges;

pub struct Brandings {
    // Replaced as a whole when the settings change, so answers to old questions have nowhere to go.
    known: Rc<RefCell<Known>>,
    changes: Entity<BrandingChanges>,
}

#[derive(Default)]
struct Known {
    entries: HashMap<String, Entry>,
    wanted: Vec<String>,
    running: usize,
    uses: u64,
}

struct Entry {
    state: State,
    // What to draw without an answer: YouTube's title, tidied up.
    tidied: Option<Rc<Branded>>,
    last_use: u64,
}

enum State {
    Asked,
    Answered(Rc<Branded>),
    Unknown,
    Failed(Instant),
}

impl Brandings {
    pub fn new(cx: &mut App) -> Self {
        Self { known: Rc::default(), changes: cx.new(|_| BrandingChanges) }
    }

    pub fn changes(&self) -> &Entity<BrandingChanges> {
        &self.changes
    }

    pub fn clear(&mut self) {
        self.known = Rc::default();
    }

    pub fn get(&self, video_id: &str, title: &str, active: &Arc<Active>, cx: &App) -> Option<Rc<Branded>> {
        let mut known = self.known.borrow_mut();
        known.uses += 1;
        let now = known.uses;
        if let Some(entry) = known.entries.get_mut(video_id) {
            entry.last_use = now;
            match &entry.state {
                State::Answered(branded) => return Some(branded.clone()),
                State::Asked | State::Unknown => return entry.tidied.clone(),
                State::Failed(at) if at.elapsed() < RETRY_AFTER => return entry.tidied.clone(),
                State::Failed(_) => {}
            }
        }
        let tidied = active.title(title);
        let tidied = tidied.map(|title| Rc::new(Branded { title: Some(title.into()), thumbnail: None, frame: None }));
        known.ask(video_id, tidied.clone(), now);
        if known.running < MAX_AT_ONCE {
            known.running += 1;
            self.work(active.clone(), cx);
        }
        tidied
    }

    fn work(&self, active: Arc<Active>, cx: &App) {
        let (known, changes) = (Rc::downgrade(&self.known), self.changes.clone());
        let backend = cx.global::<Backend>().clone();
        cx.spawn(async move |cx| {
            while let Some(video_id) = next(&known) {
                let branding = backend.run({
                    let (active, video_id) = (active.clone(), video_id.clone());
                    async move { active.branding(&video_id).await }
                });
                let branding = branding.await;
                let Some(known) = known.upgrade() else { return };
                if known.borrow_mut().answer(&video_id, branding) {
                    changes.update(cx, |_, cx| cx.notify());
                }
            }
        })
        .detach();
    }
}

fn next(known: &Weak<RefCell<Known>>) -> Option<String> {
    let known = known.upgrade()?;
    let mut known = known.borrow_mut();
    let next = known.wanted.pop();
    if next.is_none() {
        known.running -= 1;
    }
    next
}

impl Known {
    fn ask(&mut self, video_id: &str, tidied: Option<Rc<Branded>>, now: u64) {
        if self.entries.len() >= MAX_KNOWN && !self.entries.contains_key(video_id) {
            let oldest = self.entries.iter().min_by_key(|(_, entry)| entry.last_use).map(|(id, _)| id.clone());
            if let Some(oldest) = oldest {
                self.entries.remove(&oldest);
            }
        }
        if self.wanted.len() >= MAX_WANTED {
            // Asked for again if it's drawn again.
            let skipped = self.wanted.remove(0);
            self.entries.remove(&skipped);
        }
        self.entries.insert(video_id.to_owned(), Entry { state: State::Asked, tidied, last_use: now });
        self.wanted.push(video_id.to_owned());
    }

    // Returns whether there is something new to draw.
    fn answer(&mut self, video_id: &str, branding: Result<Option<Branding>>) -> bool {
        let Some(entry) = self.entries.get_mut(video_id) else { return false };
        entry.state = match branding {
            Ok(Some(branding)) => {
                let tidied = || entry.tidied.as_ref()?.title.clone();
                State::Answered(Rc::new(Branded {
                    title: branding.title.map(Into::into).or_else(tidied),
                    thumbnail: branding.thumbnail.map(Into::into),
                    frame: branding.frame.map(Into::into),
                }))
            }
            Ok(None) => State::Unknown,
            Err(_) => State::Failed(Instant::now()),
        };
        matches!(entry.state, State::Answered(_))
    }
}

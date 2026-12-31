use std::collections::VecDeque;
use std::mem::{replace, take};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use parking_lot::{Condvar, Mutex};
use tokio::sync::oneshot::Sender;

use crate::bindings::picture::{Cause, CutOut};
use crate::bindings::types::{Decision, Event, ItemChange, PageItem, Place, Press, Response, Upcoming};

const PRESSES: usize = 8;
const QUESTIONS: usize = 16;

// What waits for an extension. Bounded, because the app never waits for one: news of the same kind become one.
#[derive(Default)]
pub struct Inbox {
    mail: Mutex<Mail>,
    changed: Condvar,
    is_stopping: AtomicBool,
}

#[derive(Default)]
struct Mail {
    questions: VecDeque<Question>,
    presses: VecDeque<Press>,
    // Never more than the requests that can run at once.
    responses: VecDeque<Response>,
    has_new_settings: bool,
    has_new_playing: bool,
    position: Option<f64>,
    // One for each area that it watches, which stays for its buffer.
    pictures: Vec<PictureMail>,
    // The buffer of the one that it saw last.
    spare: Vec<u8>,
    arrivals: u64,
    // Of what it watches now. Anything else comes too late.
    revision: u64,
    has_just_seen: bool,
}

// A cut-out for the extension.
pub struct PictureMail {
    pub cut_out: CutOut,
    pub pixels: Vec<u8>,
    // Counts up, for the order. Nothing if it has seen this one.
    arrival: Option<u64>,
}

pub enum Question {
    BeforePlay(Upcoming, Sender<Decision>),
    LookAt(Place, Vec<PageItem>, Sender<Vec<ItemChange>>),
}

pub enum Job {
    Tell(Event),
    Answer(Question),
    See(PictureMail),
    // Nothing came in time.
    Idle,
    Stop,
}

impl Inbox {
    pub fn ask(&self, question: Question) {
        self.put(|mail| {
            if mail.questions.len() < QUESTIONS {
                mail.questions.push_back(question);
            }
        });
    }

    pub fn press(&self, press: Press) {
        self.put(|mail| {
            if mail.presses.len() < PRESSES {
                mail.presses.push_back(press);
            }
        });
    }

    pub fn respond(&self, response: Response) {
        self.put(|mail| mail.responses.push_back(response));
    }

    pub fn change_settings(&self) {
        self.put(|mail| mail.has_new_settings = true);
    }

    pub fn change_playing(&self) {
        self.put(|mail| mail.has_new_playing = true);
    }

    pub fn move_to(&self, position: f64) {
        self.put(|mail| mail.position = Some(position));
    }

    // Takes the place of an older one of the same area that it hasn't seen yet.
    pub fn show(&self, revision: u64, cut_out: CutOut, pixels: &[u8]) {
        self.put(|mail| {
            if revision != mail.revision {
                return;
            }
            mail.arrivals += 1;
            let known = mail.pictures.iter().position(|known| known.cut_out.id == cut_out.id);
            let index = known.unwrap_or_else(|| {
                mail.pictures.push(PictureMail { cut_out, pixels: Vec::new(), arrival: None });
                mail.pictures.len() - 1
            });
            let picture = &mut mail.pictures[index];
            let missed = picture.arrival.map(|_| picture.cut_out.cause);
            picture.cut_out = cut_out;
            // Only what it has seen counts as the one before.
            if let Some(missed @ (Cause::First | Cause::Changed)) = missed
                && cut_out.cause != Cause::First
            {
                picture.cut_out.cause = missed;
            }
            picture.arrival = picture.arrival.or(Some(mail.arrivals));
            picture.pixels.clear();
            picture.pixels.extend_from_slice(pixels);
        });
    }

    // From here on it only gets cut-outs of this revision.
    pub fn expect_pictures(&self, revision: u64) {
        let mut mail = self.mail.lock();
        mail.revision = revision;
        mail.pictures.clear();
    }

    pub fn give_back(&self, pixels: Vec<u8>) {
        self.mail.lock().spare = pixels;
    }

    pub fn stop(&self) {
        // Under the lock, or a wait that is about to begin could miss it.
        let _mail = self.mail.lock();
        self.is_stopping.store(true, Ordering::Release);
        self.changed.notify_all();
    }

    pub fn is_stopping(&self) -> bool {
        self.is_stopping.load(Ordering::Acquire)
    }

    pub fn clear(&self) {
        *self.mail.lock() = Mail::default();
    }

    pub fn next(&self, until: Option<Instant>) -> Job {
        let mut mail = self.mail.lock();
        loop {
            if self.is_stopping() {
                return Job::Stop;
            }
            if let Some(job) = mail.take() {
                return job;
            }
            match until {
                Some(until) if self.changed.wait_until(&mut mail, until).timed_out() => return Job::Idle,
                Some(_) => {}
                None => self.changed.wait(&mut mail),
            }
        }
    }

    // Leaves everything where it is. Ends early for `stop`.
    pub fn rest(&self, time: Duration) {
        let until = Instant::now() + time;
        let mut mail = self.mail.lock();
        while !self.is_stopping() && !self.changed.wait_until(&mut mail, until).timed_out() {}
    }

    fn put(&self, change: impl FnOnce(&mut Mail)) {
        change(&mut self.mail.lock());
        self.changed.notify_all();
    }
}

impl Mail {
    // The one that has waited longest. Someone who is slow would never hear of the position if these always went first.
    fn picture(&mut self) -> Option<PictureMail> {
        if take(&mut self.has_just_seen) && self.position.is_some() {
            return None;
        }
        let waiting = self.pictures.iter_mut().filter(|picture| picture.arrival.is_some());
        let picture = waiting.min_by_key(|picture| picture.arrival)?;
        picture.arrival = None;
        let pixels = replace(&mut picture.pixels, take(&mut self.spare));
        self.has_just_seen = true;
        Some(PictureMail { cut_out: picture.cut_out, pixels, arrival: None })
    }

    // A video may be waiting for the answer to a question, and a person for what a press does.
    fn take(&mut self) -> Option<Job> {
        if let Some(question) = self.questions.pop_front() {
            return Some(Job::Answer(question));
        }
        let event = if let Some(press) = self.presses.pop_front() {
            Event::Pressed(press)
        } else if let Some(response) = self.responses.pop_front() {
            Event::Response(response)
        } else if self.has_new_settings {
            self.has_new_settings = false;
            Event::SettingsChanged
        } else if self.has_new_playing {
            self.has_new_playing = false;
            Event::PlayingChanged
        } else if let Some(picture) = self.picture() {
            return Some(Job::See(picture));
        } else {
            Event::PositionChanged(self.position.take()?)
        };
        Some(Job::Tell(event))
    }
}

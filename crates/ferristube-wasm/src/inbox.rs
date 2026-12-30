use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use parking_lot::{Condvar, Mutex};
use tokio::sync::oneshot::Sender;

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
}

pub enum Question {
    BeforePlay(Upcoming, Sender<Decision>),
    LookAt(Place, Vec<PageItem>, Sender<Vec<ItemChange>>),
}

pub enum Job {
    Tell(Event),
    Answer(Question),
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
        } else {
            Event::PositionChanged(self.position.take()?)
        };
        Some(Job::Tell(event))
    }
}

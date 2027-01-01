use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, RwLock};
use std::time::Duration;

use anyhow::Error;
use ferristube_account::Identity;
use reqwest::{Error as HttpError, StatusCode};
use serde_json::{Map, Value};
use tokio::sync::watch;
use tokio::time::timeout;

use crate::api::YouTube;
use crate::player::Refused;

const MOST: usize = 200;
// The installed extensions are on disk, and the first video can be faster.
const PATIENCE: Duration = Duration::from_secs(1);

// What extensions add to the request for a video.
#[derive(Default)]
pub(crate) struct Additions {
    now: RwLock<Option<Arc<Added>>>,
    // Whether somebody has said what they are, even if it's nothing.
    are_known: watch::Sender<bool>,
    answers: Mutex<Answers>,
}

// What YouTube said to requests with them. It depends on who is signed in, so for somebody else it all starts again.
#[derive(Default)]
struct Answers {
    who: Option<Identity>,
    // After a bot check.
    are_stopped: bool,
    // The videos that it refused, the newest last.
    refused: VecDeque<String>,
}

pub(crate) struct Added {
    // The names that lead to each value, with dots between them.
    values: Vec<(String, Value)>,
    // YouTube didn't understand the request, which doesn't depend on the video.
    are_wrong: AtomicBool,
}

impl Additions {
    // Only the first videos after the start have to wait for it.
    pub async fn known(&self) {
        if *self.are_known.borrow() {
            return;
        }
        let mut known = self.are_known.subscribe();
        let _ = timeout(PATIENCE, known.wait_for(|is_known| *is_known)).await;
        self.are_known.send_replace(true);
    }

    // Nothing if this person's request for this video goes without.
    pub fn of(&self, video_id: &str, who: Option<&Identity>) -> Option<Arc<Added>> {
        let added = self.now.read().unwrap_or_else(PoisonError::into_inner).clone()?;
        let answers = self.answers(who);
        let is_out = answers.are_stopped
            || added.are_wrong.load(Ordering::Relaxed)
            || answers.refused.iter().any(|refused| refused == video_id);
        (!is_out).then_some(added)
    }

    pub fn leave_out(&self, video_id: &str, who: Option<&Identity>) {
        let mut answers = self.answers(who);
        if answers.refused.len() >= MOST {
            answers.refused.pop_front();
        }
        answers.refused.push_back(video_id.to_owned());
    }

    fn answers(&self, who: Option<&Identity>) -> MutexGuard<'_, Answers> {
        let mut answers = self.answers.lock().unwrap_or_else(PoisonError::into_inner);
        if answers.who.as_ref() != who {
            *answers = Answers { who: who.cloned(), ..Answers::default() };
        }
        answers
    }

    // Whether it's worth asking again without them.
    pub fn on_error(&self, added: &Added, error: &Error, who: Option<&Identity>) -> bool {
        if error.downcast_ref::<Refused>().is_some_and(Refused::is_bot_check) {
            self.answers(who).are_stopped = true;
            return false;
        }
        let status = error.chain().find_map(|cause| cause.downcast_ref::<HttpError>()?.status());
        let is_wrong = status == Some(StatusCode::BAD_REQUEST);
        added.are_wrong.fetch_or(is_wrong, Ordering::Relaxed);
        is_wrong
    }
}

impl Added {
    // Only where nothing is yet, so that none of them takes the place of a value of our own.
    pub fn add_to(&self, body: &mut Map<String, Value>) {
        for (path, value) in &self.values {
            add(body, path, value);
        }
    }
}

fn add(object: &mut Map<String, Value>, path: &str, value: &Value) {
    match path.split_once('.') {
        Some((name, rest)) => {
            let inner = object.entry(name).or_insert_with(|| Value::Object(Map::new()));
            if let Some(inner) = inner.as_object_mut() {
                add(inner, rest, value);
            }
        }
        None => {
            object.entry(path).or_insert_with(|| value.clone());
        }
    }
}

impl YouTube {
    // For every request from now on. Nothing here checks what they are. An app without any says so too.
    pub fn set_additions(&self, values: Vec<(String, Value)>) {
        let mut now = self.additions.now.write().unwrap_or_else(PoisonError::into_inner);
        // The same ones again keep what is known about them.
        if now.as_ref().map_or(&[][..], |added| &added.values) != values {
            *now = (!values.is_empty()).then(|| Arc::new(Added { values, are_wrong: AtomicBool::default() }));
            self.additions.answers.lock().unwrap_or_else(PoisonError::into_inner).refused.clear();
        }
        drop(now);
        self.additions.are_known.send_replace(true);
    }

    // For a video that YouTube let us have, but whose stream doesn't come. Returns false if its request had none.
    pub fn leave_out_additions(&self, video_id: &str) -> bool {
        let who = self.account().identity();
        let has_some = self.additions.of(video_id, who.as_ref()).is_some();
        if has_some {
            self.additions.leave_out(video_id, who.as_ref());
        }
        has_some
    }
}

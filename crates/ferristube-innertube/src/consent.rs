use std::collections::VecDeque;
use std::sync::{Mutex, MutexGuard, PoisonError};

use ferristube_account::Identity;
use serde_json::{Value, json};

use crate::api::YouTube;
use crate::json::text;

const MOST: usize = 500;

// What YouTube shows before a video on a sensitive topic. The video only comes once the person has agreed to it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Warning {
    // Below `Refused::reason`.
    pub detail: Option<String>,
    // On the button to go on with.
    pub agree: Option<String>,
}

#[derive(Default)]
pub(crate) struct Consents(Mutex<Agreed>);

// The videos whose warning somebody has read and agreed to, until the app closes or someone else is signed in.
#[derive(Default)]
struct Agreed {
    who: Option<Identity>,
    videos: VecDeque<String>,
}

impl Warning {
    pub(crate) fn read(playability: &Value) -> Option<Self> {
        let is_warning =
            matches!(playability["status"].as_str(), Some("CONTENT_CHECK_REQUIRED" | "AGE_CHECK_REQUIRED"));
        let message = &playability["errorScreen"]["playerErrorMessageRenderer"];
        let some = |value: &Value| text(value).filter(|text| !text.trim().is_empty());
        is_warning.then(|| Self {
            detail: some(&message["subreason"]),
            agree: some(&message["proceedButton"]["buttonRenderer"]["text"]),
        })
    }
}

impl Consents {
    // Nobody else has agreed to anything, however they came to be signed in.
    fn of(&self, who: Option<Identity>) -> MutexGuard<'_, Agreed> {
        let mut agreed = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        if agreed.who != who {
            *agreed = Agreed { who, videos: VecDeque::new() };
        }
        agreed
    }
}

impl YouTube {
    // The person has read the video's `Warning` and wants to see it.
    pub fn agree_to_warning(&self, video_id: &str) {
        if self.has_agreed_to_warning(video_id) {
            return;
        }
        let mut agreed = self.consents.of(self.account().identity());
        if agreed.videos.len() >= MOST {
            agreed.videos.pop_front();
        }
        agreed.videos.push_back(video_id.to_owned());
    }

    // What a request about a video starts with. YouTube only hears of an agreement that somebody gave.
    pub(crate) fn about_video(&self, video_id: &str) -> Value {
        let has_agreed = self.has_agreed_to_warning(video_id);
        json!({"videoId": video_id, "contentCheckOk": has_agreed, "racyCheckOk": has_agreed})
    }

    pub fn has_agreed_to_warning(&self, video_id: &str) -> bool {
        self.consents.of(self.account().identity()).videos.iter().any(|known| known == video_id)
    }
}

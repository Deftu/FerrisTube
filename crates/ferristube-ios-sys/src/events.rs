use std::sync::Arc;

use parking_lot::Mutex;

// Of each topic, while nobody listens yet.
const MOST_WAITING: usize = 16;
const TOPICS: usize = 3;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Topic {
    // The address that another app opened this one with.
    Link = 0,
    // The ID of a notification that was pressed.
    Notification = 1,
    // As above, for the one about downloads.
    Downloads = 2,
}

type Listener = Arc<dyn Fn(String) + Send + Sync>;

struct Subject {
    listener: Option<Listener>,
    waiting: Vec<String>,
}

static SUBJECTS: Mutex<[Subject; TOPICS]> =
    Mutex::new([const { Subject { listener: None, waiting: Vec::new() } }; TOPICS]);

// Replaces the last listener of the topic. What came before there was one comes right away.
pub fn listen(topic: Topic, listener: impl Fn(String) + Send + Sync + 'static) {
    let listener: Listener = Arc::new(listener);
    let waiting = {
        let subject = &mut SUBJECTS.lock()[topic as usize];
        subject.listener = Some(listener.clone());
        std::mem::take(&mut subject.waiting)
    };
    waiting.into_iter().for_each(|text| listener(text));
}

pub fn happened(topic: Topic, text: String) {
    let listener = {
        let subject = &mut SUBJECTS.lock()[topic as usize];
        match &subject.listener {
            Some(listener) => listener.clone(),
            None => {
                if subject.waiting.len() < MOST_WAITING {
                    subject.waiting.push(text);
                }
                return;
            }
        }
    };
    listener(text);
}

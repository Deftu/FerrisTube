use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::thread::{sleep, spawn};
use std::time::Duration;

use futures::channel::mpsc::{UnboundedReceiver, UnboundedSender, unbounded};

use super::microphone::Microphone;
use super::recognizer::Recognizer;
use super::speech::{Speech, samples};
use crate::{Heard, Language, Problem};

const TICK: Duration = Duration::from_millis(20);
// How long to wait for the first word.
const PATIENCE: Duration = Duration::from_secs(8);
const LONGEST: Duration = Duration::from_secs(20);
// Less than this sounds like all kinds of words.
const FIRST: Duration = Duration::from_millis(900);
// How much more there has to be before the words are worked out again.
const NEWS: Duration = Duration::from_millis(300);

// Listens until the person stops talking, or until this is dropped. Nothing of the sound is kept.
pub struct Listener {
    shared: Arc<Shared>,
}

#[derive(Default)]
pub struct Shared {
    pub is_closed: AtomicBool,
    // Nothing more is said, so only the last answer counts.
    pub is_finished: AtomicBool,
    is_busy: AtomicBool,
    level: AtomicU32,
}

struct Sound {
    samples: Vec<f32>,
    is_last: bool,
}

impl Listener {
    // `model` is the file of `MODEL`. Without a language, it's found out from what is said.
    pub fn start(model: PathBuf, language: Option<&'static Language>) -> (Self, UnboundedReceiver<Heard>) {
        let shared = Arc::<Shared>::default();
        let (heard, all_heard) = unbounded();
        let (sounds, all_sounds) = channel();
        spawn({
            let (shared, heard) = (shared.clone(), heard.clone());
            move || recognize(&model, language, &all_sounds, &shared, &heard)
        });
        spawn({
            let shared = shared.clone();
            move || {
                if let Err(problem) = listen(&sounds, &shared, &heard) {
                    let _ = heard.unbounded_send(Heard::Failed(problem));
                    shared.is_closed.store(true, Ordering::Relaxed);
                }
            }
        });
        (Self { shared }, all_heard)
    }

    // Doesn't wait for the pause at the end.
    pub fn finish(&self) {
        self.shared.is_finished.store(true, Ordering::Relaxed);
    }

    // How loud it is now, from 0 to 1.
    pub fn level(&self) -> f32 {
        f32::from_bits(self.shared.level.load(Ordering::Relaxed))
    }
}

impl Drop for Listener {
    fn drop(&mut self) {
        self.shared.is_closed.store(true, Ordering::Relaxed);
    }
}

fn listen(sounds: &Sender<Sound>, shared: &Shared, heard: &UnboundedSender<Heard>) -> Result<(), Problem> {
    let mut microphone = Microphone::open()?;
    let _ = heard.unbounded_send(Heard::Listening);
    let (mut sound, mut speech, mut sent) = (Vec::new(), Speech::default(), 0);
    loop {
        sleep(TICK);
        if shared.is_closed.load(Ordering::Relaxed) {
            return Ok(());
        }
        microphone.read(&mut sound)?;
        speech.follow(&sound);
        shared.level.store(speech.level().to_bits(), Ordering::Relaxed);
        let is_over = speech.is_over() || shared.is_finished.load(Ordering::Relaxed);
        let Some(start) = speech.start() else {
            if is_over || sound.len() > samples(PATIENCE) {
                return Err(Problem::NothingHeard);
            }
            // It was only a knock.
            sent = 0;
            continue;
        };
        if is_over || sound.len() - start > samples(LONGEST) {
            drop(microphone);
            shared.is_finished.store(true, Ordering::Relaxed);
            let _ = heard.unbounded_send(Heard::Ended);
            let _ = sounds.send(Sound { samples: sound[start..speech.end()].to_vec(), is_last: true });
            return Ok(());
        }
        let next = if sent == 0 { start + samples(FIRST) } else { sent + samples(NEWS) };
        // In a pause there is nothing new.
        if speech.end() > next && !shared.is_busy.swap(true, Ordering::AcqRel) {
            sent = speech.end();
            let _ = sounds.send(Sound { samples: sound[start..].to_vec(), is_last: false });
        }
    }
}

fn recognize(
    model: &Path,
    language: Option<&'static Language>,
    sounds: &Receiver<Sound>,
    shared: &Shared,
    heard: &UnboundedSender<Heard>,
) {
    let work = || {
        let mut recognizer = Recognizer::load(model, language)?;
        while let Ok(Sound { samples, is_last }) = sounds.recv() {
            let words = recognizer.words(samples, is_last, shared)?;
            shared.is_busy.store(false, Ordering::Release);
            let Some(words) = words else { continue };
            let _ = heard.unbounded_send(match (is_last, words.is_empty()) {
                (true, true) => Heard::Failed(Problem::NothingHeard),
                (true, false) => Heard::Done(words),
                (false, true) => continue,
                (false, false) => Heard::Words(words),
            });
        }
        Ok(())
    };
    if let Err(error) = work() {
        shared.is_closed.store(true, Ordering::Relaxed);
        let _ = heard.unbounded_send(Heard::Failed(Problem::Other(error)));
    }
}

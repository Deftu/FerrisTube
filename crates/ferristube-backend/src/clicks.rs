use std::cell::Cell;
use std::rc::Rc;

use futures::channel::oneshot::{Receiver, Sender, channel};

// Lets changes go out one after the other, so that the last click counts.
#[derive(Default)]
pub struct Turns(Cell<Option<Receiver<()>>>);

// The next one starts when this is dropped.
pub struct Turn {
    before: Option<Receiver<()>>,
    _after: Sender<()>,
}

impl Turns {
    pub fn take(&self) -> Turn {
        let (after, next) = channel();
        Turn { before: self.0.replace(Some(next)), _after: after }
    }
}

impl Turn {
    pub async fn start(&mut self) {
        if let Some(before) = self.before.take() {
            let _ = before.await;
        }
    }
}

// Something of the person's that YouTube keeps and that a click changes, like a rating. The changes go out one
// after the other. A copy stands for the same clicks.
pub struct Clicks<T>(Rc<Sent<T>>);

struct Sent<T> {
    // What YouTube has said last, for when it refuses what is shown.
    known: Cell<T>,
    // What it was before the changes that are on their way.
    before: Cell<T>,
    pending: Cell<usize>,
    turns: Turns,
}

pub struct Settled<T> {
    pub value: T,
    pub has_changed: bool,
}

impl<T> Clone for Clicks<T> {
    fn clone(&self) -> Self {
        Self(self.0.clone())
    }
}

impl<T: Copy + PartialEq> Clicks<T> {
    pub fn new(known: T) -> Self {
        let (known, before) = (Cell::new(known), Cell::new(known));
        Self(Rc::new(Sent { known, before, pending: Cell::default(), turns: Turns::default() }))
    }

    pub fn is(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.0, &other.0)
    }

    pub fn is_waiting(&self) -> bool {
        self.0.pending.get() > 0
    }

    // Has to be followed by `settle`.
    pub fn take_turn(&self) -> Turn {
        let sent = &self.0;
        if !self.is_waiting() {
            sent.before.set(sent.known.get());
        }
        sent.pending.set(sent.pending.get() + 1);
        sent.turns.take()
    }

    // `accepted` is what YouTube has now, or nothing if it refused the change. Returns what to show once no
    // later change is on its way.
    pub fn settle(&self, accepted: Option<T>) -> Option<Settled<T>> {
        let sent = &self.0;
        if let Some(value) = accepted {
            sent.known.set(value);
        }
        sent.pending.set(sent.pending.get() - 1);
        let value = sent.known.get();
        (!self.is_waiting()).then(|| Settled { value, has_changed: value != sent.before.get() })
    }

    // YouTube said it somewhere else.
    pub fn learn(&self, value: T) {
        self.0.known.set(value);
    }
}

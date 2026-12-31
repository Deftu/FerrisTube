use futures::channel::mpsc::{UnboundedReceiver, UnboundedSender, unbounded};
use parking_lot::Mutex;

struct Answer {
    is_refused: bool,
    listener: Option<UnboundedSender<bool>>,
}

static ANSWER: Mutex<Answer> = Mutex::new(Answer { is_refused: false, listener: None });

pub fn refusals() -> UnboundedReceiver<bool> {
    let (sender, receiver) = unbounded();
    let mut answer = ANSWER.lock();
    if answer.is_refused {
        let _ = sender.unbounded_send(true);
    }
    answer.listener = Some(sender);
    receiver
}

pub fn tell(is_refused: bool) {
    let mut answer = ANSWER.lock();
    if answer.is_refused != is_refused {
        answer.is_refused = is_refused;
        if let Some(listener) = &answer.listener {
            let _ = listener.unbounded_send(is_refused);
        }
    }
}

use anyhow::{Error, Result, anyhow};
use ferristube_account::Identity;
use ferristube_innertube::{ChatAnswer, ChatBatch, ChatForm, ChatLink, ChatView, EditFailure, LiveChat};
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};
use tokio::task::AbortHandle;

use crate::backend::Backend;

// What the chat is told to do.
pub enum Order {
    Choose(ChatView),
    // Of a replay, in seconds of the video. Each one is answered with a batch.
    Position(f64),
    Send { form: ChatForm, text: String },
    Rest,
    GoOn,
}

// What comes back from it.
pub enum News {
    Batch(Box<ChatBatch>),
    Answer(Result<ChatAnswer, EditFailure>),
    Over,
    Lost(Error),
}

// Talks to YouTube about one chat, for one person. Dropping it hangs up.
pub struct Worker {
    orders: UnboundedSender<Order>,
    task: AbortHandle,
}

struct Job {
    chat: LiveChat,
    who: Option<Identity>,
    news: UnboundedSender<News>,
}

impl Worker {
    pub fn start(backend: &Backend, link: &ChatLink, who: Option<Identity>) -> (Self, UnboundedReceiver<News>) {
        let (orders, inbox) = unbounded_channel();
        let (news, outbox) = unbounded_channel();
        let chat = LiveChat::new(backend.youtube.clone(), link);
        let job = Job { chat, who, news };
        let task = backend.runtime.spawn(job.run(inbox)).abort_handle();
        (Self { orders, task }, outbox)
    }

    pub fn order(&self, order: Order) {
        // It has only stopped if nobody listens any more.
        let _ = self.orders.send(order);
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        self.task.abort();
    }
}

impl Job {
    async fn run(mut self, mut orders: UnboundedReceiver<Order>) {
        let is_live = !self.chat.is_replay();
        let (mut goes_on, mut is_resting) = (is_live, false);
        loop {
            let news = tokio::select! {
                biased;
                order = orders.recv() => match order {
                    None => return,
                    Some(Order::Choose(view)) => {
                        self.chat.choose(&view);
                        goes_on = is_live;
                        continue;
                    }
                    Some(Order::Rest) => {
                        is_resting = true;
                        continue;
                    }
                    Some(Order::GoOn) => {
                        is_resting = false;
                        continue;
                    }
                    Some(Order::Position(position)) => {
                        match self.chat.replay(position).await {
                            Ok(batch) => News::Batch(Box::new(batch)),
                            Err(error) => News::Lost(error),
                        }
                    }
                    Some(Order::Send { form, text }) => News::Answer(self.send(&form, &text).await),
                },
                batch = self.chat.next(), if goes_on && !is_resting => {
                    goes_on = matches!(batch, Ok(Some(_)));
                    match batch {
                        Ok(Some(batch)) => News::Batch(Box::new(batch)),
                        Ok(None) => News::Over,
                        Err(error) => News::Lost(error),
                    }
                }
            };
            if self.news.send(news).is_err() {
                return;
            }
        }
    }

    async fn send(&self, form: &ChatForm, text: &str) -> Result<ChatAnswer, EditFailure> {
        let who = self.who.as_ref().ok_or_else(|| EditFailure::Refused(anyhow!("nobody is signed in")))?;
        self.chat.send(who, form, text).await
    }
}

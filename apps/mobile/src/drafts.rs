use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context as _, Error, Result};
use ferristube_account::Identity;
use ferristube_backend::{Backend, owner_key, read_file, replace_file};
use ferristube_innertube::{
    Comment, CommentAnswer, CommentSource, EditAction, EditFailure, EditedComment, ReplyAction, RichText, YouTube,
};
use gpui::{App, AppContext, Context, Entity, EventEmitter, Global, SharedString, Task};
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use tokio::time::{sleep, timeout};

use crate::Phone;

const FILE: &str = "drafts.json";
// Past that, the oldest ones that never went out are dropped.
const MOST: usize = 50;
const WRITE_AFTER: Duration = Duration::from_secs(1);
// After this, the answer counts as lost.
const PATIENCE: Duration = Duration::from_secs(30);
// YouTube needs a moment to list a new comment.
const LOOK_AFTER: Duration = Duration::from_secs(3);
// In the English that comments come in.
const JUST_NOW: [&str; 4] = ["now", "second", "1 minute", "2 minutes"];

// Something the person writes: where it goes, and what the field begins with.
#[derive(Clone)]
pub struct Writing {
    // The video or post of a comment, or the comment that is answered or changed.
    pub about: SharedString,
    // Whom a reply is for.
    pub to: Option<SharedString>,
    pub start: SharedString,
    pub way: Way,
    // Where a comment shows up that YouTube took without saying so.
    pub check: Option<(CommentSource, String)>,
}

#[derive(Clone)]
pub enum Way {
    Comment { params: String },
    Reply(ReplyAction),
    Edit(EditAction),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stage {
    Written,
    Sending,
    // It went out and no answer came, so it may be there.
    Unsure,
}

pub enum DraftEvent {
    Commented { about: SharedString, comment: Option<Box<Comment>> },
    Replied { to: SharedString, reply: Option<Box<Comment>> },
    Edited { comment: SharedString, edited: EditedComment, text: String },
    Say(SharedString),
}

#[derive(Clone, Serialize, Deserialize)]
struct Draft {
    // As `owner_key` names them.
    owner: String,
    place: String,
    text: String,
    // Written down before it goes out. If the app ends before the answer, nobody knows what became of it.
    was_sent: bool,
}

// Every text that isn't at YouTube yet. They live longer than the field they were typed into, on the disk too, and each
// of them goes out once.
pub struct Drafts {
    backend: Backend,
    file: PathBuf,
    // The newest last.
    drafts: Vec<Draft>,
    sending: HashMap<Key, Task<()>>,
    // The newest text for the disk.
    wanted: Arc<Mutex<Vec<u8>>>,
    write: Option<Task<()>>,
}

// The owner and the place.
type Key = (String, String);

pub struct AllDrafts(Entity<Drafts>);

impl Global for AllDrafts {}

impl EventEmitter<DraftEvent> for Drafts {}

impl Drafts {
    pub fn of(cx: &App) -> Entity<Self> {
        cx.global::<AllDrafts>().0.clone()
    }

    pub fn load(cx: &mut App) {
        let file = cx.global::<Phone>().folders.files.join(FILE);
        let drafts = read_file(&file).unwrap_or_else(|error| {
            log::error!("the drafts can't be read: {error:#}");
            Vec::new()
        });
        let backend = cx.global::<Backend>().clone();
        let (sending, wanted) = (HashMap::new(), Arc::default());
        let all = cx.new(|_| Self { backend, file, drafts, sending, wanted, write: None });
        cx.set_global(AllDrafts(all));
    }

    fn owner(&self) -> Option<String> {
        self.backend.youtube.account().identity().map(|who| owner_key(&who))
    }

    fn find(&self, (owner, place): &Key) -> Option<usize> {
        self.drafts.iter().position(|draft| draft.owner == *owner && draft.place == *place)
    }

    pub fn of_comment(&self, about: &str) -> Option<(SharedString, Stage)> {
        self.at(place_of_comment(about))
    }

    pub fn of_writing(&self, writing: &Writing) -> Option<(SharedString, Stage)> {
        self.at(writing.place())
    }

    fn at(&self, place: String) -> Option<(SharedString, Stage)> {
        let key = (self.owner()?, place);
        let draft = &self.drafts[self.find(&key)?];
        let stage = match draft.was_sent {
            false => Stage::Written,
            true if self.sending.contains_key(&key) => Stage::Sending,
            true => Stage::Unsure,
        };
        Some((draft.text.clone().into(), stage))
    }

    // Follows the field. One that is empty, or as it began, leaves nothing behind.
    pub fn keep(&mut self, writing: &Writing, text: &str, cx: &mut Context<Self>) {
        let is_nothing = text.trim().is_empty() || text == writing.start.as_ref();
        self.put(writing, (!is_nothing).then_some(text));
        if self.write.is_none() {
            self.write = Some(cx.spawn(async move |this, cx| {
                cx.background_executor().timer(WRITE_AFTER).await;
                let _ = this.update(cx, |this, _| this.flush());
            }));
        }
        cx.notify();
    }

    fn put(&mut self, writing: &Writing, text: Option<&str>) {
        let Some(owner) = self.owner() else { return };
        let key = (owner, writing.place());
        if self.sending.contains_key(&key) {
            return;
        }
        match (self.find(&key), text) {
            // It may be there already, however it's changed now.
            (Some(at), Some(text)) => text.clone_into(&mut self.drafts[at].text),
            (Some(at), None) => drop(self.drafts.remove(at)),
            (None, Some(text)) => {
                // One that may be at YouTube stays, or it could go out again.
                let oldest = self.drafts.iter().position(|draft| !draft.was_sent);
                if let Some(oldest) = oldest.filter(|_| self.drafts.len() >= MOST) {
                    self.drafts.remove(oldest);
                }
                let (owner, place) = key;
                self.drafts.push(Draft { owner, place, text: text.to_owned(), was_sent: false });
            }
            (None, None) => {}
        }
    }

    // The system can end the app at any time once it's out of sight.
    pub fn flush(&mut self) {
        if self.write.take().is_some() {
            let write = self.write_down();
            self.backend.finish(write);
        }
    }

    fn write_down(&self) -> impl Future<Output = Result<()>> + Send + use<> {
        let (file, wanted, backend) = (self.file.clone(), self.wanted.clone(), self.backend.clone());
        let text = serde_json::to_vec(&self.drafts).context("the drafts can't be written");
        let text = text.map(|text| *wanted.lock() = text);
        async move {
            text?;
            backend.run_blocking(move || save(&file, &wanted)).await
        }
    }

    // Nothing happens for one that is on its way. One that may be there only goes out again if `is_certain`.
    pub fn send(&mut self, writing: &Writing, text: &str, is_certain: bool, cx: &mut Context<Self>) {
        let Some(who) = self.backend.youtube.account().identity() else { return };
        self.put(writing, Some(text));
        let key = (owner_key(&who), writing.place());
        let Some(at) = self.find(&key).filter(|_| !self.sending.contains_key(&key)) else { return };
        if self.drafts[at].was_sent && writing.is_once() && !is_certain {
            return;
        }
        self.drafts[at].was_sent = true;
        self.write = None;
        let text = text.trim().to_owned();
        let (written, youtube) = (self.write_down(), self.backend.youtube.clone());
        let answer = self.backend.run({
            let (writing, text) = (writing.clone(), text.clone());
            async move {
                if let Err(error) = written.await {
                    log::warn!("a draft isn't on the disk: {error:#}");
                }
                Ok(writing.deliver(&youtube, &who, &text).await)
            }
        });
        let task = cx.spawn({
            let (key, writing) = (key.clone(), writing.clone());
            async move |this, cx| {
                let outcome = answer.await.unwrap_or_else(Outcome::Lost);
                let _ = this.update(cx, |this, cx| this.finish(&key, &writing, text, outcome, cx));
            }
        });
        self.sending.insert(key, task);
        cx.notify();
    }

    fn finish(&mut self, key: &Key, writing: &Writing, text: String, outcome: Outcome, cx: &mut Context<Self>) {
        if let Some(task) = self.sending.remove(key) {
            // It's the one that runs right now.
            task.detach();
        }
        let is_edit = !writing.is_once();
        let about = writing.about.clone();
        // Whether the draft stays, and still counts as sent then.
        let (event, kept) = match outcome {
            Outcome::Posted(comment) => match writing.way {
                Way::Reply(_) => (DraftEvent::Replied { to: about, reply: comment }, None),
                _ => (DraftEvent::Commented { about, comment }, None),
            },
            Outcome::Changed(edited) => {
                let typed = || RichText { text: text.as_str().into(), ..RichText::default() };
                let edited = edited.unwrap_or_else(|| EditedComment { content: typed(), published: None });
                (DraftEvent::Edited { comment: about, edited, text }, None)
            }
            Outcome::Refused(reason) => {
                let plain = if is_edit { "Couldn't save. Try again." } else { "Couldn't post. Try again." };
                (DraftEvent::Say(reason.map_or(plain.into(), Into::into)), Some(false))
            }
            Outcome::Lost(error) => {
                log::warn!("nobody knows whether a comment was sent: {error:#}");
                (DraftEvent::Say("No answer from YouTube".into()), Some(!is_edit))
            }
        };
        match (self.find(key), kept) {
            (Some(at), Some(was_sent)) => self.drafts[at].was_sent = was_sent,
            (Some(at), None) => drop(self.drafts.remove(at)),
            (None, _) => {}
        }
        self.write = None;
        let write = self.write_down();
        self.backend.finish(write);
        let is_unseen = |event: &DraftEvent| {
            matches!(event, DraftEvent::Commented { comment: None, .. } | DraftEvent::Replied { reply: None, .. })
        };
        if is_unseen(&event) {
            cx.emit(DraftEvent::Say("Posted".into()));
        }
        cx.emit(event);
        cx.notify();
    }
}

enum Outcome {
    // Without the comment if YouTube took it but didn't send it back.
    Posted(Option<Box<Comment>>),
    Changed(Option<EditedComment>),
    // Nothing happened. With YouTube's reason, if it gave one.
    Refused(Option<String>),
    // It may be there.
    Lost(Error),
}

impl Outcome {
    fn of<T>(answer: Result<CommentAnswer<T>, EditFailure>, done: impl FnOnce(T) -> Self) -> Self {
        match answer {
            Ok(CommentAnswer::Done(sent)) => done(sent),
            Ok(CommentAnswer::Refused(reason)) => Self::Refused(reason),
            Err(EditFailure::Refused(error)) => {
                log::warn!("a comment wasn't sent: {error:#}");
                Self::Refused(None)
            }
            Err(EditFailure::Unclear(error)) => Self::Lost(error),
        }
    }
}

fn place_of_comment(about: &str) -> String {
    format!("comment/{about}")
}

impl Writing {
    fn place(&self) -> String {
        match self.way {
            Way::Comment { .. } => place_of_comment(&self.about),
            Way::Reply(_) => format!("reply/{}", self.about),
            Way::Edit(_) => format!("edit/{}", self.about),
        }
    }

    // Changing a comment to the same text twice does no harm.
    pub fn is_once(&self) -> bool {
        !matches!(self.way, Way::Edit(_))
    }

    async fn deliver(&self, youtube: &YouTube, who: &Identity, text: &str) -> Outcome {
        let posted = |comment: Option<Comment>| Outcome::Posted(comment.map(Box::new));
        let sent = async {
            match &self.way {
                Way::Comment { params } => Outcome::of(youtube.post_comment(who, params, text).await, posted),
                Way::Reply(action) => Outcome::of(youtube.post_reply(who, action, text).await, posted),
                Way::Edit(action) => Outcome::of(youtube.edit_comment(who, action, text).await, Outcome::Changed),
            }
        };
        match timeout(PATIENCE, sent).await.unwrap_or_else(|late| Outcome::Lost(late.into())) {
            Outcome::Lost(error) => match self.look_for(youtube, text).await {
                Some(comment) => posted(Some(comment)),
                None => Outcome::Lost(error),
            },
            outcome => outcome,
        }
    }

    // The person's own words, if they are among the newest ones and from just now.
    async fn look_for(&self, youtube: &YouTube, text: &str) -> Option<Comment> {
        let (source, token) = self.check.as_ref()?;
        sleep(LOOK_AFTER).await;
        let page = timeout(PATIENCE, youtube.comments(*source, token)).await.ok()?.ok()?;
        page.threads.into_iter().find(|comment| {
            let is_new = comment.published.as_deref().is_some_and(|age| JUST_NOW.iter().any(|word| age.contains(word)));
            is_new && comment.actions.edit.is_some() && comment.content.text.trim() == text
        })
    }
}

// Nobody else writes over it meanwhile, and the newest text is also the last one there.
fn save(file: &Path, wanted: &Mutex<Vec<u8>>) -> Result<()> {
    replace_file(file, &wanted.lock())
}

mod card;
mod emojis;
mod facts;
mod menu;
mod render;

use std::collections::VecDeque;
use std::mem::take;
use std::time::{Duration, Instant};

use ferristube_account::Identity;
use ferristube_backend::Backend;
use ferristube_backend::chat::{News, Order, Worker};
use ferristube_innertube::{
    ChatBatch, ChatClosed, ChatEmoji, ChatEvent, ChatForm, ChatGone, ChatInput, ChatLink, ChatOffer, ChatView, Target,
};
use ferristube_text::errors;
use ferristube_ui::chat::{ChatEmojis, Paint, Shown};
use ferristube_ui::theme::Theme;
use gpui::{
    App, AsyncApp, Context, Entity, EventEmitter, ScrollHandle, SharedString, Subscription, Task, WeakEntity, px,
};
use tokio::sync::mpsc::UnboundedReceiver;

pub use self::emojis::{Covered, emoji_grid};
pub use self::facts::LiveClock;
use crate::account::Deed;
use crate::drafts::{DraftEvent, Drafts, Stage, Way, Writing};
use crate::sheet::Menu;

// How often a batch puts more messages on screen. Each time, the chat is laid out once, however many there are.
const DRIP: Duration = Duration::from_millis(200);
// How long the others wait below the person's own new message. Beside a poll, they would push it out of sight at once.
const OWN_STAYS: Duration = Duration::from_secs(2);
// In which time they come after that.
const CATCH_UP: Duration = Duration::from_secs(1);
const SECOND: Duration = Duration::from_secs(1);
// After a longer break, the chat starts again with what is new by then.
const LONG_BREAK: Duration = Duration::from_secs(30);
// How far the video has to move before a replay is asked for more, in seconds.
const MOMENT: f64 = 1.0;

pub enum LiveChatEvent {
    Follow(Target),
    // To a page that only the website has.
    Outside(String),
    Say(SharedString),
    Needs(Deed),
    Menu(Menu),
    Write(Box<Writing>),
}

// The chat of a live stream, or of one that is over. It only talks to YouTube while somebody sees it.
pub struct LiveChat {
    backend: Backend,
    video_id: SharedString,
    channel_id: Option<String>,
    offer: Option<ChatOffer>,
    is_seen: bool,
    line: Option<Line>,
    state: State,
    shown: Shown,
    waiting: VecDeque<ChatEvent>,
    drip: Option<Task<()>>,
    drip_ends: Instant,
    // Set while the person's own message is the last one.
    waits_until: Option<Instant>,
    ticker_clock: Option<Task<()>>,
    views: Vec<ChatView>,
    view_scroll: ScrollHandle,
    own_emojis: Vec<ChatEmoji>,
    emojis: ChatEmojis,
    // What the person writes with, or why they can't.
    form: Option<ChatForm>,
    closed: Option<ChatClosed>,
    // Where the video is, for a replay.
    moment: Option<f64>,
    // While YouTube is asked for the menu of a message, or for the reasons of a report.
    menu_load: Option<Task<()>>,
    // How many seconds the person still has to wait, and the text that says so.
    wait: (u64, SharedString),
    _subscriptions: [Subscription; 4],
}

// The connection.
struct Line {
    worker: Worker,
    who: Option<Identity>,
    // Whether nothing has come yet.
    is_fresh: bool,
    resting_since: Option<Instant>,
    // Of a replay: the last moment that was asked for, and whether its answer is still missing.
    asked: Option<f64>,
    is_asking: bool,
    _news: Task<()>,
}

#[derive(Clone, PartialEq, Eq)]
enum State {
    Loading,
    Open,
    Over,
    Lost(SharedString),
}

impl EventEmitter<LiveChatEvent> for LiveChat {}

impl LiveChat {
    pub fn new(cx: &mut Context<Self>) -> Self {
        let drafts = Drafts::of(cx);
        let subscriptions = [
            cx.observe_global::<Theme>(|this, cx| {
                let paint = Self::paint(cx);
                this.shown.repaint(&paint);
                cx.notify();
            }),
            cx.observe_global::<Covered>(|_, cx| cx.notify()),
            cx.observe(&drafts, |this, _, cx| {
                if this.is_seen {
                    cx.notify();
                }
            }),
            cx.subscribe(&drafts, |this, _: Entity<Drafts>, event: &DraftEvent, cx| this.on_draft(event, cx)),
        ];
        Self {
            backend: cx.global::<Backend>().clone(),
            video_id: SharedString::default(),
            channel_id: None,
            offer: None,
            is_seen: false,
            line: None,
            state: State::Loading,
            shown: Shown::default(),
            waiting: VecDeque::new(),
            drip: None,
            drip_ends: Instant::now(),
            waits_until: None,
            ticker_clock: None,
            views: Vec::new(),
            view_scroll: ScrollHandle::new(),
            own_emojis: Vec::new(),
            emojis: ChatEmojis::new(&[]),
            form: None,
            closed: None,
            moment: None,
            menu_load: None,
            wait: Default::default(),
            _subscriptions: subscriptions,
        }
    }

    fn paint(cx: &App) -> Paint {
        Paint::new(cx.global::<Theme>().clone(), None)
    }

    // For another video, or for somebody else.
    pub fn open(
        &mut self,
        video_id: SharedString,
        channel_id: Option<String>,
        offer: Option<ChatOffer>,
        cx: &mut Context<Self>,
    ) {
        self.hang_up(cx);
        self.video_id = video_id;
        self.channel_id = channel_id;
        self.offer = offer;
        self.moment = None;
        self.form = None;
        if self.is_seen {
            self.connect(cx);
        }
        cx.notify();
    }

    fn hang_up(&mut self, cx: &Context<Self>) {
        self.line = None;
        self.state = State::Loading;
        self.forget_messages(cx);
        self.views.clear();
        self.closed = None;
        self.menu_load = None;
    }

    fn forget_messages(&mut self, cx: &Context<Self>) {
        self.shown = Shown::default();
        self.waiting.clear();
        self.drip = None;
        self.waits_until = None;
        self.ticker_clock = None;
        self.follow_list(cx);
    }

    fn link(&self) -> Option<&ChatLink> {
        match &self.offer {
            Some(ChatOffer::Open(link)) => Some(link),
            _ => None,
        }
    }

    pub fn is_offered(&self) -> bool {
        self.offer.is_some()
    }

    pub fn is_replay(&self) -> bool {
        self.link().is_some_and(|link| link.is_replay)
    }

    // Why there is no chat, in YouTube's words.
    fn reason(&self) -> Option<&str> {
        match &self.offer {
            Some(ChatOffer::Closed(reason)) => Some(reason),
            _ => None,
        }
    }

    // Messages wait while the person reads further up, and come once the list is at its end again.
    fn follow_list(&self, cx: &Context<Self>) {
        let this = cx.weak_entity();
        self.shown.list.set_scroll_handler(move |event, _, cx| {
            let is_at_end = event.is_following_tail;
            // The list is still in use while it tells this.
            let this = this.clone();
            cx.defer(move |cx| {
                let _ = this.update(cx, |this, cx| {
                    if is_at_end && this.shown.has_held() {
                        let paint = Self::paint(cx);
                        this.shown.release(&paint);
                    }
                    cx.notify();
                });
            });
        });
    }

    pub fn is_at_top(&self) -> bool {
        let list = &self.shown.list;
        let top = list.logical_scroll_top();
        // One that fits into the panel has no way to go.
        list.max_offset_for_scrollbar().y <= px(0.0) || (top.item_ix == 0 && top.offset_in_item <= px(0.0))
    }

    pub fn is_seen(&self) -> bool {
        self.is_seen
    }

    pub fn set_seen(&mut self, is_seen: bool, cx: &mut Context<Self>) {
        if self.is_seen == is_seen {
            return;
        }
        self.is_seen = is_seen;
        if is_seen {
            self.go_on(cx);
            cx.notify();
        } else {
            self.rest();
        }
    }

    fn rest(&mut self) {
        self.drip = None;
        self.ticker_clock = None;
        if let Some(line) = self.line.as_mut().filter(|line| line.resting_since.is_none()) {
            line.resting_since = Some(Instant::now());
            line.worker.order(Order::Rest);
        }
    }

    fn go_on(&mut self, cx: &mut Context<Self>) {
        let is_replay = self.is_replay();
        let who = self.backend.youtube.account().identity();
        if self.line.as_ref().is_some_and(|line| line.who != who) {
            self.form = None;
        }
        let Some(line) = self.line.as_mut().filter(|line| line.who == who) else {
            self.hang_up(cx);
            return self.connect(cx);
        };
        let Some(since) = line.resting_since.take() else { return };
        if !is_replay && since.elapsed() > LONG_BREAK && self.state != State::Over {
            // Only the messages are out of date.
            self.forget_messages(cx);
            return self.connect(cx);
        }
        line.worker.order(Order::GoOn);
        self.show_waiting(self.waiting.len(), cx);
    }

    fn connect(&mut self, cx: &mut Context<Self>) {
        let Some(link) = self.link().cloned() else { return };
        let who = self.backend.youtube.account().identity();
        let (worker, news) = Worker::start(&self.backend, &link, who.clone());
        self.state = State::Loading;
        self.line = Some(Line {
            worker,
            who,
            is_fresh: true,
            resting_since: None,
            asked: None,
            is_asking: false,
            _news: cx.spawn(async move |this, cx| Self::listen(this, news, cx).await),
        });
        self.ask_for_moment();
    }

    async fn listen(this: WeakEntity<Self>, mut news: UnboundedReceiver<News>, cx: &mut AsyncApp) {
        while let Some(news) = news.recv().await {
            if this.update(cx, |this, cx| this.on_news(news, cx)).is_err() {
                return;
            }
        }
    }

    fn retry(&mut self, cx: &mut Context<Self>) {
        self.hang_up(cx);
        self.connect(cx);
        cx.notify();
    }

    // A replay wants to know where the video is.
    pub fn wants_moment(&self) -> bool {
        self.is_seen && self.is_replay()
    }

    pub fn show_moment(&mut self, moment: f64) {
        self.moment = Some(moment);
        self.ask_for_moment();
    }

    fn ask_for_moment(&mut self) {
        let (is_replay, moment) = (self.is_replay(), self.moment);
        let Some(line) = self.line.as_mut().filter(|line| is_replay && !line.is_asking) else { return };
        let is_new = |moment: &f64| line.asked.is_none_or(|asked| (moment - asked).abs() >= MOMENT);
        if let Some(moment) = moment.filter(is_new) {
            line.asked = Some(moment);
            line.is_asking = true;
            line.worker.order(Order::Position(moment));
        }
    }

    fn on_news(&mut self, news: News, cx: &mut Context<Self>) {
        match news {
            News::Batch(batch) => self.on_batch(*batch, cx),
            // Messages go out with the drafts, and never through here.
            News::Answer(_) => {}
            News::Over => {
                self.state = State::Over;
                self.form = None;
                self.closed = None;
            }
            News::Lost(error) => {
                log::warn!("the chat stopped: {error:#}");
                let theirs = error.downcast_ref::<ChatGone>().and_then(|gone| gone.reason.clone());
                let theirs = theirs.filter(|_| !self.is_replay());
                self.state = State::Lost(theirs.map_or_else(|| errors::CHAT_LOST.get().into(), Into::into));
            }
        }
        cx.notify();
    }

    fn on_batch(&mut self, batch: ChatBatch, cx: &mut Context<Self>) {
        let Some(line) = &mut self.line else { return };
        line.is_asking = false;
        let is_first = take(&mut line.is_fresh);
        if self.state == State::Loading {
            self.state = State::Open;
        }
        if !batch.views.is_empty() {
            self.views = batch.views;
        }
        if !batch.emojis.is_empty() && batch.emojis != self.own_emojis {
            self.emojis = ChatEmojis::new(&batch.emojis);
            self.own_emojis = batch.emojis;
        }
        match batch.input {
            Some(ChatInput::Open(form)) => {
                self.closed = None;
                // The one that a message went out with is the only one that knows it when the chat brings it.
                if self.form.is_none() || !self.is_message_out(cx) {
                    self.form = Some(form);
                }
            }
            Some(ChatInput::Closed(closed)) => {
                self.form = None;
                self.closed = Some(closed);
            }
            None => {}
        }
        self.settle_message(&batch.events, cx);
        let starts_again = batch.events.iter().any(|event| matches!(event, ChatEvent::Cleared));
        self.waiting.extend(batch.events);
        if is_first || starts_again || batch.spread.is_zero() {
            self.drip = None;
            self.show_waiting(self.waiting.len(), cx);
        } else if !self.waiting.is_empty() && self.is_seen {
            self.drip_ends = Instant::now() + batch.spread;
            self.drip.get_or_insert_with(|| {
                cx.spawn(async move |this, cx| {
                    while this.update(cx, Self::drip_some).unwrap_or(false) {
                        cx.background_executor().timer(DRIP).await;
                    }
                })
            });
        }
        // The video went on while this one was on its way.
        self.ask_for_moment();
    }

    // As on the site, what came at once shows up little by little until the next answer.
    fn drip_some(&mut self, cx: &mut Context<Self>) -> bool {
        let now = Instant::now();
        if self.waits_until.is_some_and(|until| until > now) {
            return true;
        }
        if self.waits_until.take().is_some() {
            self.drip_ends = self.drip_ends.max(now + CATCH_UP);
        }
        let left = self.drip_ends.saturating_duration_since(Instant::now());
        let steps = usize::try_from(left.as_millis() / DRIP.as_millis()).unwrap_or(1).max(1);
        self.show_waiting(self.waiting.len().div_ceil(steps), cx);
        if self.waiting.is_empty() {
            self.drip = None;
        }
        !self.waiting.is_empty()
    }

    fn show_waiting(&mut self, count: usize, cx: &mut Context<Self>) {
        let paint = Self::paint(cx);
        self.shown.show(self.waiting.drain(..count), &paint);
        if self.is_seen && !self.shown.tickers.is_empty() && self.ticker_clock.is_none() {
            self.start_tickers(cx);
        }
        cx.notify();
    }

    fn start_tickers(&mut self, cx: &Context<Self>) {
        self.ticker_clock = Some(cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(SECOND).await;
                let goes_on = this.update(cx, |this, cx| {
                    this.shown.tickers.pass();
                    cx.notify();
                    if this.shown.tickers.is_empty() {
                        this.ticker_clock = None;
                    }
                    this.ticker_clock.is_some()
                });
                if !goes_on.unwrap_or(false) {
                    break;
                }
            }
        }));
    }

    fn choose_view(&mut self, index: usize, cx: &mut Context<Self>) {
        if let (Some(view), Some(line)) = (self.views.get(index), &mut self.line)
            && !view.is_current
        {
            line.worker.order(Order::Choose(view.clone()));
            line.asked = None;
            self.waiting.clear();
            for (other, view) in self.views.iter_mut().enumerate() {
                view.is_current = other == index;
            }
            self.state = State::Loading;
            self.ask_for_moment();
        }
        cx.notify();
    }

    fn go_down(&mut self, cx: &mut Context<Self>) {
        let paint = Self::paint(cx);
        self.shown.go_down(&paint);
        cx.notify();
    }

    fn draft(&self, cx: &App) -> Option<(SharedString, Stage)> {
        Drafts::of(cx).read(cx).of_chat(&self.video_id)
    }

    fn is_message_out(&self, cx: &App) -> bool {
        matches!(self.draft(cx), Some((_, Stage::Sending | Stage::Unsure)))
    }

    // An answer can get lost, or come later than the message itself.
    fn settle_message(&mut self, events: &[ChatEvent], cx: &mut Context<Self>) {
        let Some(form) = &self.form else { return };
        let is_there = events.iter().any(|event| matches!(event, ChatEvent::Added(item) if form.is_last_sent(item)));
        if is_there && self.is_message_out(cx) {
            let id = self.video_id.clone();
            Drafts::of(cx).update(cx, |drafts, cx| drafts.settle_chat(&id, cx));
            self.go_down(cx);
        }
    }

    fn on_draft(&mut self, event: &DraftEvent, cx: &mut Context<Self>) {
        let DraftEvent::Chatted { about, events } = event else { return };
        if *about == self.video_id && self.line.is_some() {
            let paint = Self::paint(cx);
            self.shown.go_down(&paint);
            self.shown.show(events.iter().cloned(), &paint);
            self.waits_until = Some(Instant::now() + OWN_STAYS);
            cx.notify();
        }
    }

    fn write(&self, cx: &mut Context<Self>) {
        let Some(form) = self.form.clone() else { return };
        cx.emit(LiveChatEvent::Write(Box::new(Writing {
            about: self.video_id.clone(),
            to: None,
            start: SharedString::default(),
            way: Way::Chat(Box::new(form)),
            emojis: self.emojis.clone(),
            check: None,
        })));
    }
}

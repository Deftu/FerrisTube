mod composer;
mod disguise;
mod emoji_picker;
mod menu;
mod people;
mod popout;
mod reactions;
mod render;

use std::collections::VecDeque;
use std::mem::take;
use std::rc::Rc;
use std::time::{Duration, Instant};

use ferristube_account::Identity;
use ferristube_backend::chat::{News, Order, Worker};
use ferristube_innertube::{
    ChatAnswer, ChatBatch, ChatClosed, ChatEmoji, ChatEvent, ChatGone, ChatInput, ChatLink, ChatOffer, ChatView,
    EditFailure, ReportForm, Target,
};
use ferristube_text::errors;
use ferristube_ui::chat::{ChatEmojis, Disguise, Paint, Shown};
use gpui::prelude::*;
use gpui::{App, Context, Entity, EventEmitter, SharedString, Subscription, Task, WeakEntity, Window};
use tokio::sync::mpsc::UnboundedReceiver;

use self::composer::{Composer, ComposerEvent};
use self::people::People;
pub use self::popout::ChatWindow;
use self::reactions::Reactions;
use super::on_screen::OnScreen;
use crate::backend::Backend;
use crate::browser::open_in_browser;
use crate::confirm::Confirm;
use crate::page_menu::PageMenu;
use crate::player::PlayerView;
use crate::streamer::Streamer;
use crate::theme::Theme;

// How often a batch puts more messages on screen.
const DRIP: Duration = Duration::from_millis(100);
const SECOND: Duration = Duration::from_secs(1);
// Nobody sees a panel that wasn't drawn for this long after it asked for it.
const UNSEEN: Duration = Duration::from_secs(2);
// After a longer break, the chat starts again with what is new by then.
const LONG_BREAK: Duration = Duration::from_secs(30);

pub enum ChatPanelEvent {
    Open(Target),
    SignIn,
    Notice(SharedString),
    Report(ReportForm),
    // Into a window of its own.
    PopOut,
}

// The chat of a live stream, or of one that is over.
pub struct ChatPanel {
    backend: Backend,
    // A window of the chat can outlive the one with the player.
    player: WeakEntity<PlayerView>,
    video_id: String,
    channel_id: Option<SharedString>,
    offer: Option<ChatOffer>,
    is_hidden: bool,
    line: Option<Line>,
    shown: Shown,
    waiting: VecDeque<ChatEvent>,
    drip: Option<Task<()>>,
    drip_ends: Instant,
    ticker_clock: Option<Task<()>>,
    views: Vec<ChatView>,
    is_choosing_view: bool,
    emojis: Vec<ChatEmoji>,
    composer: Option<(Entity<Composer>, Subscription)>,
    closed: Option<ChatClosed>,
    state: State,
    last_draw: Instant,
    asked_to_draw: Option<Instant>,
    on_screen: OnScreen,
    menu: Entity<PageMenu>,
    // While YouTube is asked for the menu of a message.
    menu_load: Option<Task<()>>,
    confirm: Entity<Confirm>,
    people: Option<People>,
    shows_people: bool,
    shows_times: bool,
    reactions: Reactions,
    // Whether it has a window of its own.
    is_popped: bool,
    pub width: f32,
    pub height: f32,
    _repaints: [Subscription; 2],
}

// The connection while the panel is open.
struct Line {
    worker: Worker,
    who: Option<Identity>,
    // Whether nothing has come yet.
    is_fresh: bool,
    resting_since: Option<Instant>,
    // Of a replay: the last position that was asked for, and whether its answer is still missing.
    position: Option<f64>,
    is_asking: bool,
    clock: Option<Task<()>>,
    _news: Task<()>,
}

#[derive(Clone, PartialEq, Eq)]
enum State {
    Loading,
    Open,
    Over,
    Lost(SharedString),
}

impl EventEmitter<ChatPanelEvent> for ChatPanel {}

impl ChatPanel {
    pub fn new(player: Entity<PlayerView>, cx: &mut Context<Self>) -> Self {
        Composer::bind_keys(cx);
        let repaint = |this: &mut Self, cx: &mut Context<Self>| {
            let paint = this.paint(cx);
            this.shown.repaint(&paint);
            if let Some(people) = &mut this.people {
                people.repaint(&paint);
            }
            cx.notify();
        };
        let repaints = [cx.observe_global::<Theme>(repaint), cx.observe_global::<Streamer>(repaint)];
        let now = Instant::now();
        Self {
            backend: cx.global::<Backend>().clone(),
            player: player.downgrade(),
            video_id: String::new(),
            channel_id: None,
            offer: None,
            is_hidden: false,
            line: None,
            shown: Shown::default(),
            waiting: VecDeque::new(),
            drip: None,
            drip_ends: now,
            ticker_clock: None,
            views: Vec::new(),
            is_choosing_view: false,
            emojis: Vec::new(),
            composer: None,
            closed: None,
            state: State::Loading,
            last_draw: now,
            asked_to_draw: None,
            on_screen: OnScreen::default(),
            menu: cx.new(PageMenu::new),
            menu_load: None,
            confirm: cx.new(Confirm::new),
            people: None,
            shows_people: false,
            shows_times: false,
            reactions: Reactions::default(),
            is_popped: false,
            width: 0.0,
            height: 0.0,
            _repaints: repaints,
        }
    }

    // The same chat with a connection of its own, for another window.
    pub fn popped(&mut self, cx: &mut Context<Self>) -> Option<Entity<Self>> {
        let player = self.player.upgrade()?;
        let (video_id, channel_id, offer) = (self.video_id.clone(), self.channel_id.clone(), self.offer.clone());
        let shows_times = self.shows_times;
        self.set_hidden(true, cx);
        Some(cx.new(|cx| {
            let mut popped = Self::new(player, cx);
            popped.open(&video_id, channel_id, offer, true, cx);
            popped.is_popped = true;
            popped.shows_times = shows_times;
            popped
        }))
    }

    pub fn video_id(&self) -> &str {
        &self.video_id
    }

    fn paint(&self, cx: &App) -> Paint {
        let me = cx.global::<Streamer>().hidden().map(|me| me.clone() as Rc<dyn Disguise>);
        Paint::new(cx.global::<Theme>().clone(), me).with_times(self.shows_times)
    }

    pub fn open(
        &mut self,
        video_id: &str,
        channel_id: Option<SharedString>,
        offer: Option<ChatOffer>,
        is_open: bool,
        cx: &mut Context<Self>,
    ) {
        self.close(cx);
        video_id.clone_into(&mut self.video_id);
        self.channel_id = channel_id;
        self.offer = offer;
        self.is_hidden = !is_open;
        cx.notify();
    }

    // Also forgets what was being written.
    pub fn close(&mut self, cx: &mut Context<Self>) {
        self.offer = None;
        self.hang_up(cx);
        cx.notify();
    }

    fn hang_up(&mut self, cx: &mut Context<Self>) {
        self.line = None;
        self.shown = Shown::default();
        self.waiting.clear();
        self.drip = None;
        self.ticker_clock = None;
        self.views.clear();
        self.is_choosing_view = false;
        self.emojis.clear();
        self.composer = None;
        self.closed = None;
        self.people = None;
        self.shows_people = false;
        self.reactions = Reactions::default();
        self.menu_load = None;
        self.menu.update(cx, PageMenu::drop_entries);
        self.confirm.update(cx, Confirm::drop_question);
        self.state = State::Loading;
        self.asked_to_draw = None;
        self.watch_list(cx);
    }

    pub fn is_shown(&self) -> bool {
        self.offer.is_some()
    }

    pub fn is_hidden(&self) -> bool {
        self.is_hidden
    }

    pub fn show(&mut self, cx: &mut Context<Self>) {
        if self.is_hidden {
            self.set_hidden(false, cx);
        }
    }

    fn link(&self) -> Option<&ChatLink> {
        match &self.offer {
            Some(ChatOffer::Open(link)) => Some(link),
            _ => None,
        }
    }

    fn is_replay(&self) -> bool {
        self.link().is_some_and(|link| link.is_replay)
    }

    fn set_hidden(&mut self, is_hidden: bool, cx: &mut Context<Self>) {
        self.is_hidden = is_hidden;
        self.hang_up(cx);
        cx.notify();
    }

    // Messages wait while the person reads further up, and come once the list is at its end again.
    fn watch_list(&self, cx: &Context<Self>) {
        let this = cx.weak_entity();
        self.shown.list.set_scroll_handler(move |event, _, cx| {
            let is_at_end = event.is_following_tail;
            // The list is still in use while it tells this.
            let this = this.clone();
            cx.defer(move |cx| {
                let _ = this.update(cx, |this, cx| {
                    if is_at_end && this.shown.has_held() {
                        let paint = this.paint(cx);
                        this.shown.release(&paint);
                    }
                    cx.notify();
                });
            });
        });
    }

    fn connect(&mut self, cx: &mut Context<Self>) {
        let Some(link) = self.link().cloned() else { return };
        let who = self.backend.youtube.account().identity();
        let (worker, news) = Worker::start(&self.backend, &link, who.clone());
        let clock = link.is_replay.then(|| Self::follow_player(cx));
        self.state = State::Loading;
        self.line = Some(Line {
            worker,
            who,
            is_fresh: true,
            resting_since: None,
            position: None,
            is_asking: false,
            clock,
            _news: cx.spawn(async move |this, cx| Self::listen(this, news, cx).await),
        });
    }

    async fn listen(this: WeakEntity<Self>, mut news: UnboundedReceiver<News>, cx: &mut gpui::AsyncApp) {
        while let Some(news) = news.recv().await {
            if this.update(cx, |this, cx| this.on_news(news, cx)).is_err() {
                return;
            }
        }
    }

    fn on_news(&mut self, news: News, cx: &mut Context<Self>) {
        match news {
            News::Batch(batch) => self.on_batch(*batch, cx),
            News::Answer(answer) => self.on_answer(answer, cx),
            News::Over => {
                self.state = State::Over;
                self.composer = None;
                self.closed = None;
            }
            News::Lost(error) => {
                log::warn!("the chat stopped: {error:#}");
                let theirs = error.downcast_ref::<ChatGone>().and_then(|gone| gone.reason.clone());
                let theirs = theirs.filter(|_| !self.is_replay());
                self.state = State::Lost(theirs.map_or_else(|| errors::CHAT_LOST.get().into(), Into::into));
                self.composer = None;
                if let Some(line) = &mut self.line {
                    line.clock = None;
                }
            }
        }
        self.redraw(cx);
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
        if !batch.emojis.is_empty() {
            self.emojis = batch.emojis;
        }
        match batch.input {
            Some(ChatInput::Open(form)) => {
                self.closed = None;
                if self.composer.is_none() {
                    let composer = cx.new(|cx| Composer::new(form, ChatEmojis::new(&self.emojis), cx));
                    let events = cx.subscribe(&composer, |this, _, event, cx| this.on_composer(event, cx));
                    self.composer = Some((composer, events));
                }
            }
            Some(ChatInput::Closed(closed)) => {
                self.composer = None;
                self.closed = Some(closed);
            }
            None => {}
        }
        if let Some(people) = batch.people {
            self.people = Some(People::new(people, &self.paint(cx)));
        }
        self.float(&batch.reactions, batch.spread, cx);
        let starts_again = batch.events.iter().any(|event| matches!(event, ChatEvent::Cleared));
        self.waiting.extend(batch.events);
        if is_first || starts_again || batch.spread.is_zero() {
            self.drip = None;
            self.show_waiting(self.waiting.len(), cx);
        } else if !self.waiting.is_empty() {
            self.drip_ends = Instant::now() + batch.spread;
            self.drip.get_or_insert_with(|| {
                cx.spawn(async move |this, cx| {
                    while this.update(cx, Self::drip_some).unwrap_or(false) {
                        cx.background_executor().timer(DRIP).await;
                    }
                })
            });
        }
    }

    // As on the site, what came at once shows up little by little until the next answer.
    fn drip_some(&mut self, cx: &mut Context<Self>) -> bool {
        let left = self.drip_ends.saturating_duration_since(Instant::now());
        let steps = (left.as_millis() / DRIP.as_millis()).max(1) as usize;
        self.show_waiting(self.waiting.len().div_ceil(steps), cx);
        if self.waiting.is_empty() {
            self.drip = None;
        }
        !self.waiting.is_empty()
    }

    fn show_waiting(&mut self, count: usize, cx: &mut Context<Self>) {
        let paint = self.paint(cx);
        self.shown.show(self.waiting.drain(..count), &paint);
        if !self.shown.tickers.is_empty() && self.ticker_clock.is_none() {
            self.start_tickers(cx);
        }
        cx.notify();
    }

    fn start_tickers(&mut self, cx: &mut Context<Self>) {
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

    // Asks for the messages of the moment that the video is at.
    fn follow_player(cx: &Context<Self>) -> Task<()> {
        cx.spawn(async move |this, cx| {
            while this.update(cx, Self::ask_for_moment).is_ok() {
                cx.background_executor().timer(SECOND).await;
            }
        })
    }

    fn ask_for_moment(&mut self, cx: &mut Context<Self>) {
        let position = self.player.upgrade().and_then(|player| player.read(cx).position(&self.video_id));
        let Some(line) = self.line.as_mut().filter(|line| !line.is_asking) else { return };
        if position.is_none() || position == line.position {
            return;
        }
        line.position = position;
        line.is_asking = true;
        line.worker.order(Order::Position(position.unwrap_or_default()));
    }

    // Asks for a frame. If the last one never came, the page is closed or hidden, and the chat rests.
    fn redraw(&mut self, cx: &mut Context<Self>) {
        match self.asked_to_draw {
            Some(asked) if self.last_draw < asked => {
                if asked.elapsed() > UNSEEN {
                    self.rest();
                }
            }
            _ => self.asked_to_draw = Some(Instant::now()),
        }
        cx.notify();
    }

    fn rest(&mut self) {
        let Some(line) = self.line.as_mut().filter(|line| line.resting_since.is_none()) else { return };
        line.resting_since = Some(Instant::now());
        line.clock = None;
        line.worker.order(Order::Rest);
        self.drip = None;
        self.ticker_clock = None;
        self.reactions = Reactions::default();
    }

    // The panel is on screen.
    fn on_draw(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.last_draw = Instant::now();
        let mut on_screen = take(&mut self.on_screen);
        on_screen.mark(window, cx, |this| &mut this.on_screen, |this, _| this.rest());
        self.on_screen = on_screen;
        if self.is_hidden || self.link().is_none() {
            return;
        }
        let who = self.backend.youtube.account().identity();
        if self.line.as_ref().is_some_and(|line| line.who != who) {
            self.hang_up(cx);
        }
        let is_replay = self.is_replay();
        let Some(line) = &mut self.line else { return self.connect(cx) };
        let Some(since) = line.resting_since.take() else { return };
        if !is_replay && since.elapsed() > LONG_BREAK && self.state != State::Over {
            // Only the messages are out of date.
            self.shown = Shown::default();
            self.waiting.clear();
            self.watch_list(cx);
            return self.connect(cx);
        }
        line.worker.order(Order::GoOn);
        if is_replay {
            line.clock = Some(Self::follow_player(cx));
        }
        self.show_waiting(self.waiting.len(), cx);
    }

    fn retry(&mut self, cx: &mut Context<Self>) {
        self.hang_up(cx);
        cx.notify();
    }

    fn choose_view(&mut self, index: usize, cx: &mut Context<Self>) {
        self.is_choosing_view = false;
        if let (Some(view), Some(line)) = (self.views.get(index), &mut self.line)
            && !view.is_current
        {
            line.worker.order(Order::Choose(view.clone()));
            line.position = None;
            self.waiting.clear();
            for (other, view) in self.views.iter_mut().enumerate() {
                view.is_current = other == index;
            }
            self.state = State::Loading;
        }
        cx.notify();
    }

    fn on_composer(&mut self, event: &ComposerEvent, cx: &mut Context<Self>) {
        match event {
            ComposerEvent::Send { form, text } => {
                if let Some(line) = &self.line {
                    line.worker.order(Order::Send { form: form.clone(), text: text.clone() });
                }
            }
            ComposerEvent::SuperChat => {
                open_in_browser(&format!("https://www.youtube.com/watch?v={}", self.video_id), cx);
            }
        }
    }

    fn join(&self, cx: &Context<Self>) {
        if let Some(channel_id) = &self.channel_id {
            open_in_browser(&format!("https://www.youtube.com/channel/{channel_id}/join"), cx);
        }
    }

    fn on_answer(&mut self, answer: Result<ChatAnswer, EditFailure>, cx: &mut Context<Self>) {
        let Some((composer, _)) = &self.composer else { return };
        match answer {
            Ok(ChatAnswer::Sent(events)) => {
                composer.update(cx, Composer::on_sent);
                let paint = self.paint(cx);
                self.shown.go_down(&paint);
                self.shown.show(events.into_iter(), &paint);
            }
            Ok(ChatAnswer::Refused { reason, wait }) => {
                composer.update(cx, |composer, cx| composer.on_refused(reason, wait, cx));
            }
            Err(failure) => {
                log::warn!("the message wasn't sent: {failure}");
                composer.update(cx, |composer, cx| match failure {
                    EditFailure::Refused(_) => composer.on_refused(None, None, cx),
                    EditFailure::Unclear(_) => composer.on_lost(cx),
                });
            }
        }
    }
}

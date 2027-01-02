use std::mem::take;

use anyhow::Result;
use ferristube_account::Identity;
use ferristube_backend::{Word, word};
use ferristube_innertube::{
    EditFailure, FeedKind, FeedbackToken, History, HistoryAction, HistorySearch, HistorySwitch, YouTube,
};
use ferristube_tidy::Part;
use gpui::prelude::*;
use gpui::{App, Context, Entity, EventEmitter, Pixels, SharedString, Subscription, Task, TextSpot, Window, div, px};
use log::Level;

use crate::autoscroll::Scroller;
use crate::backend::{Backend, unless_offline};
use crate::card_list::Spot;
use crate::cards::notice;
use crate::extensions::{Extensions, hides};
use crate::feed_heading::{FeedHeading, HeadingEvent};
use crate::feed_view::{FeedView, Placeholder, Removal, Retry};
use crate::find::{Findable, More, Texts};
use crate::history_column::{HistoryColumn, HistoryEvent};
use crate::left_off::left_off;
use crate::library::{Subscriptions, library_changes};
use crate::navigation::PageEvent;
use crate::past_searches::past_searches;
use crate::placeholder::GridOf;
use crate::playlist_form::{FormEvent, PlaylistForm};
use crate::scrollbar::page_scrollbar;
use crate::settings::Settings;
use crate::shelf::{Filling, HasShelf, Shelf};
use crate::theme::Theme;

pub struct FeedPage {
    backend: Backend,
    kind: FeedKind,
    // At most one of each kind. The open one is last.
    feeds: Shelf<OpenFeed>,
    hides_home: bool,
    // Home was opened while it's hidden, so nothing has loaded.
    is_home_waiting: bool,
    form: Entity<PlaylistForm>,
    is_form_wanted: bool,
    _subscriptions: [Subscription; 3],
}

struct OpenFeed {
    kind: FeedKind,
    // Whose feed this is. Changes only go out for them.
    who: Option<Identity>,
    view: Entity<FeedView>,
    // Only the history has one.
    column: Option<Entity<HistoryColumn>>,
    scroller: Option<Scroller>,
    load: Option<Task<()>>,
    seen_changes: u64,
    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<PageEvent> for FeedPage {}

impl HasShelf for FeedPage {
    fn filling(&self, _: &App) -> Filling {
        self.feeds.filling(|_| true)
    }

    fn drop_page(&mut self, used: u64, _: &mut Context<Self>) {
        self.feeds.drop_page(used);
    }
}

impl FeedPage {
    pub fn new(cx: &mut Context<Self>) -> Self {
        let extensions = cx.observe_global::<Extensions>(|this, cx| {
            this.hides_home = hides(Part::HomeVideos, cx);
            if this.is_home_waiting && !this.is_hidden() {
                this.open(this.kind, cx);
            }
            cx.notify();
        });
        let form = cx.new(PlaylistForm::new);
        let subscriptions = [
            extensions,
            cx.subscribe(&form, |_, _, event: &PageEvent, cx| cx.emit(event.clone())),
            cx.subscribe(&form, |this, _, event: &FormEvent, cx| {
                if matches!(event, FormEvent::Created) {
                    this.load(FeedKind::Playlists, cx);
                }
            }),
        ];
        Self {
            backend: cx.global::<Backend>().clone(),
            kind: FeedKind::Home,
            feeds: Shelf::default(),
            hides_home: hides(Part::HomeVideos, cx),
            is_home_waiting: false,
            form,
            is_form_wanted: false,
            _subscriptions: subscriptions,
        }
    }

    // Keeps what is already there if the same one is opened again.
    pub fn open(&mut self, kind: FeedKind, cx: &mut Context<Self>) {
        self.kind = kind;
        self.is_home_waiting = self.is_hidden() && self.current().is_none();
        if self.is_home_waiting {
            cx.notify();
            return;
        }
        if let Some(feed) = self.feeds.take(|feed| feed.kind == kind) {
            self.feeds.push(feed);
        }
        let changes = changes_to(kind, cx);
        match self.current() {
            Some(feed) if feed.seen_changes != changes => self.load(kind, cx),
            Some(feed) if feed.load.is_some() || !feed.view.read(cx).has_failed() => {}
            Some(_) => self.load(kind, cx),
            None => {
                let feed = self.build(kind, cx);
                self.feeds.push(feed);
                self.load(kind, cx);
            }
        }
        cx.notify();
    }

    fn build(&self, kind: FeedKind, cx: &mut Context<Self>) -> OpenFeed {
        let has_heading = kind != FeedKind::Home && self.backend.youtube.account().is_signed_in();
        let column = (has_heading && kind == FeedKind::History).then(|| cx.new(HistoryColumn::new));
        let heading = has_heading.then(|| cx.new(|_| FeedHeading::new(kind, column.clone())));
        let view = cx.new(|cx| {
            let view = FeedView::new(heading.clone().map(Into::into), cx);
            match kind {
                FeedKind::Home => view
                    .with_hiding(Spot::Home)
                    .with_per_row()
                    .with_public_videos()
                    .with_placeholder(Placeholder::GridWithChips),
                FeedKind::Subscriptions => {
                    let is_list = cx.global::<Settings>().subscriptions_as_list;
                    view.with_hiding(Spot::Subscriptions).with_per_row().with_list(is_list).with_public_videos()
                }
                FeedKind::History => view.with_placeholder(Placeholder::List),
                FeedKind::Playlists | FeedKind::YourVideos | FeedKind::You => {
                    view.with_placeholder(Placeholder::Grid(GridOf::PlainVideos))
                }
            }
        });
        let mut subscriptions = vec![
            cx.subscribe(&view, |_, _, event: &PageEvent, cx| cx.emit(event.clone())),
            cx.subscribe(&view, move |this, _, _: &Retry, cx| this.load(kind, cx)),
            cx.subscribe(&view, |this, _, removal: &Removal, cx| this.remove(removal.clone(), cx)),
        ];
        if let Some(heading) = &heading {
            subscriptions.push(cx.subscribe(heading, |_, _, event: &PageEvent, cx| cx.emit(event.clone())));
            let view = view.clone();
            subscriptions.push(cx.subscribe(heading, move |this, _, event: &HeadingEvent, cx| match event {
                HeadingEvent::NewPlaylist => {
                    this.is_form_wanted = true;
                    cx.notify();
                }
                HeadingEvent::LayoutChanged => {
                    let is_list = cx.global::<Settings>().subscriptions_as_list;
                    view.update(cx, |view, cx| view.set_list(is_list, cx));
                }
            }));
        }
        if let Some(column) = &column {
            subscriptions.push(cx.observe(column, |_, _, cx| cx.notify()));
            subscriptions.push(cx.subscribe(column, |this, _, event: &HistoryEvent, cx| match event {
                HistoryEvent::Search => this.load(FeedKind::History, cx),
                HistoryEvent::Change(switch) => this.change_history(switch.clone(), cx),
            }));
        }
        let scroller = view.read(cx).scroller();
        OpenFeed { kind, who: None, view, column, scroller, load: None, seen_changes: 0, _subscriptions: subscriptions }
    }

    // For when someone else is signed in, or nobody.
    pub fn forget(&mut self, cx: &mut Context<Self>) {
        self.is_home_waiting = false;
        self.feeds.clear();
        self.form.update(cx, PlaylistForm::dismiss);
    }

    // So that Home loads anew. The others stay for the way back.
    pub fn forget_home(&mut self) {
        self.is_home_waiting = false;
        self.feeds.take(|feed| feed.kind == FeedKind::Home);
    }

    pub fn title(&self, cx: &App) -> Option<SharedString> {
        match self.kind {
            FeedKind::Home => None,
            FeedKind::Subscriptions => Some(word(Word::Subscriptions, cx)),
            FeedKind::History => Some("Watch history".into()),
            FeedKind::Playlists => Some(word(Word::Playlists, cx)),
            FeedKind::YourVideos => Some("Your videos".into()),
            FeedKind::You => Some(word(Word::You, cx)),
        }
    }

    pub fn scroller(&self) -> Option<Scroller> {
        self.current().filter(|_| !self.is_hidden())?.scroller.clone()
    }

    pub fn is_waiting(&self, cx: &App) -> bool {
        self.current().is_none_or(|feed| feed.view.read(cx).is_waiting())
    }

    fn is_hidden(&self) -> bool {
        self.kind == FeedKind::Home && self.hides_home
    }

    fn current(&self) -> Option<&OpenFeed> {
        self.feeds.iter().find(|feed| feed.kind == self.kind)
    }

    fn feed_mut(&mut self, kind: FeedKind) -> Option<&mut OpenFeed> {
        self.feeds.iter_mut().find(|feed| feed.kind == kind)
    }

    fn load(&mut self, kind: FeedKind, cx: &mut Context<Self>) {
        let (youtube, changes) = (self.backend.youtube.clone(), changes_to(kind, cx));
        let Some(feed) = self.feeds.iter_mut().find(|feed| feed.kind == kind) else { return };
        feed.who = youtube.account().identity();
        feed.seen_changes = changes;
        feed.view.update(cx, |view, cx| view.set(None, cx));
        let search = feed.column.as_ref().and_then(|column| column.read(cx).search());
        let who = feed.who.clone().filter(|_| kind == FeedKind::History);
        let is_search = search.is_some();
        let loaded = self.backend.run(async move { read(&youtube, kind, who, search).await });
        feed.load = Some(cx.spawn(async move |this, cx| {
            let loaded = loaded.await;
            let _ = this.update(cx, |this, cx| {
                let Some(feed) = this.feed_mut(kind) else { return };
                feed.load = None;
                match loaded {
                    Ok(loaded) => {
                        // The answer to a search leaves the column out.
                        if let Some(column) = feed.column.as_ref().filter(|_| !is_search) {
                            if let Some(who) = &feed.who {
                                past_searches(cx).learn(who, &loaded.tools, cx.global::<Backend>());
                            }
                            column.update(cx, |column, cx| column.set_tools(loaded.tools, cx));
                        }
                        feed.view.update(cx, |view, cx| view.set(Some(loaded.feed), cx));
                    }
                    Err(error) => {
                        log::log!(unless_offline(&error, Level::Error), "{kind:?} didn't load: {error:#}");
                        feed.view.update(cx, |view, cx| view.fail(cx));
                    }
                }
            });
        }));
    }

    fn remove(&mut self, removal: Removal, cx: &mut Context<Self>) {
        let subject = "whether the video was removed from your watch history";
        let refusal = "The video wasn't removed. Try again.";
        let done = |_: &mut App| {};
        self.send(removal.token.clone(), subject, refusal, cx, done, move |feed, is_done, cx| {
            if !is_done {
                feed.view.update(cx, |view, cx| view.put_back(&removal, cx));
            }
            None
        });
    }

    fn change_history(&mut self, switch: HistorySwitch, cx: &mut Context<Self>) {
        let empties = switch.action == HistoryAction::Clear && !switch.is_about_searches;
        if empties && let Some(feed) = self.feed_mut(FeedKind::History) {
            feed.view.update(cx, |view, cx| view.set_emptied(true, cx));
        }
        let (subject, refusal) = match switch.action {
            HistoryAction::Clear => ("whether your history was cleared", "Your history wasn't cleared. Try again."),
            HistoryAction::Pause => ("whether your history was paused", "Your history wasn't paused. Try again."),
            HistoryAction::Resume => {
                ("whether your history was turned on", "Your history wasn't turned on. Try again.")
            }
        };
        let clears_searches = switch.action == HistoryAction::Clear && switch.is_about_searches;
        let clear_own = move |cx: &mut App| {
            if empties {
                left_off(cx).clear_own(cx.global::<Backend>());
            }
            if clears_searches {
                past_searches(cx).clear_own(cx.global::<Backend>());
            }
        };
        self.send(switch.token.clone(), subject, refusal, cx, clear_own, move |feed, is_done, cx| {
            if !is_done {
                feed.view.update(cx, |view, cx| view.set_emptied(false, cx));
                if let Some(column) = &feed.column {
                    column.update(cx, HistoryColumn::end_change);
                }
            }
            Some(switch.done.clone())
        });
    }

    // `done` is for what is kept on this computer, also if the page is gone by then. `settle` goes on with the page,
    // and returns what to say if that is more than a refusal.
    fn send(
        &mut self,
        token: FeedbackToken,
        subject: &'static str,
        refusal: &'static str,
        cx: &mut Context<Self>,
        done: impl FnOnce(&mut App) + 'static,
        settle: impl FnOnce(&mut OpenFeed, bool, &mut Context<Self>) -> Option<Option<String>> + 'static,
    ) {
        let Some(feed) = self.feed_mut(FeedKind::History) else { return };
        let Some(who) = feed.who.clone() else { return };
        let page = feed.view.entity_id();
        let youtube = self.backend.youtube.clone();
        let sent = self.backend.run({
            let who = who.clone();
            async move { Ok(youtube.give_feedback(&who, &token).await) }
        });
        cx.spawn(async move |this, cx| {
            let result = sent.await.unwrap_or_else(|error| Err(EditFailure::Unclear(error)));
            let _ = this.update(cx, |this, cx| {
                let is_same_person = this.backend.youtube.account().identity().as_ref() == Some(&who);
                // It may be someone else's by now, or have loaded again.
                let feed = this.feed_mut(FeedKind::History).filter(|feed| feed.view.entity_id() == page);
                let is_new_page = is_same_person && feed.is_none();
                let notice = match result {
                    Ok(()) => {
                        if is_same_person {
                            done(cx);
                        }
                        let switched = feed.and_then(|feed| settle(feed, true, cx));
                        if switched.is_some() || is_new_page {
                            this.reload_history(cx);
                        }
                        switched.flatten()
                    }
                    Err(EditFailure::Refused(error)) => {
                        log::warn!("YouTube refused a change to the history: {error:#}");
                        if let Some(feed) = feed {
                            settle(feed, false, cx);
                        }
                        Some(refusal.into())
                    }
                    Err(EditFailure::Unclear(error)) => {
                        log::warn!("the answer to a change to the history got lost: {error:#}");
                        if feed.is_some() {
                            this.reload_history(cx);
                        }
                        Some(format!("YouTube didn't answer, so it's unclear {subject}."))
                    }
                };
                if let Some(notice) = notice {
                    cx.emit(PageEvent::Notice(notice.into()));
                }
            });
        })
        .detach();
    }

    fn reload_history(&mut self, cx: &mut Context<Self>) {
        if let Some(column) = self.feed_mut(FeedKind::History).and_then(|feed| feed.column.clone()) {
            column.update(cx, HistoryColumn::clear_search);
        }
        self.load(FeedKind::History, cx);
    }
}

// A feed that was loaded with another number is old.
fn changes_to(kind: FeedKind, cx: &mut App) -> u64 {
    match kind {
        FeedKind::Playlists | FeedKind::You => library_changes(cx),
        FeedKind::Subscriptions => Subscriptions::of(cx).read(cx).changes,
        FeedKind::Home | FeedKind::History | FeedKind::YourVideos => 0,
    }
}

async fn read(
    youtube: &YouTube,
    kind: FeedKind,
    who: Option<Identity>,
    search: Option<(HistorySearch, String)>,
) -> Result<History> {
    match (who, search) {
        (Some(who), Some((search, query))) => youtube.search_history(&who, &search, &query).await,
        (Some(who), None) => youtube.history(&who).await,
        (None, _) => Ok(History { feed: youtube.feed(kind).await?, ..History::default() }),
    }
}

impl Findable for FeedPage {
    fn texts(&mut self, texts: &mut Texts, cx: &mut Context<Self>) {
        if let Some(feed) = self.current().map(|feed| &feed.view).filter(|_| !self.is_hidden()) {
            feed.update(cx, |feed, cx| feed.texts(texts, cx));
        }
    }

    fn scrollers(&self, _: TextSpot, _: &Context<Self>) -> Vec<Scroller> {
        self.scroller().into_iter().collect()
    }

    fn show(&mut self, spot: TextSpot, window: &mut Window, cx: &mut Context<Self>) -> Option<Pixels> {
        self.current()?.view.update(cx, |feed, cx| feed.show(spot, window, cx))
    }

    fn unfold(&mut self, spot: TextSpot, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(feed) = self.current().map(|feed| &feed.view) {
            feed.update(cx, |feed, cx| feed.unfold(spot, window, cx));
        }
    }

    fn more(&self, cx: &Context<Self>) -> More {
        self.current().map(|feed| &feed.view).map_or(More::Nothing, |feed| feed.read(cx).what_follows())
    }

    fn load_next(&mut self, cx: &mut Context<Self>) {
        if let Some(feed) = self.current().map(|feed| &feed.view) {
            feed.update(cx, Findable::load_next);
        }
    }
}

impl Render for FeedPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let page = div().relative().size_full();
        if self.is_hidden() {
            let text = notice("Search for something to watch".into(), None, cx.global::<Theme>());
            return page.flex().items_center().justify_center().px_6().child(text);
        }
        if take(&mut self.is_form_wanted) {
            cx.defer_in(window, |this, window, cx| {
                this.form.update(cx, |form, cx| form.create("New playlist", Vec::new(), window, cx));
            });
        }
        let column = self.current().and_then(|feed| feed.column.clone());
        let side = column.as_ref().map_or(0.0, |column| column.read(cx).side(window, cx));
        if let Some(feed) = self.current() {
            feed.view.update(cx, |view, _| view.set_side(side));
        }
        page.flex()
            .children(self.current().map(|feed| div().flex_1().min_w_0().h_full().child(feed.view.clone())))
            .children(
                column.filter(|_| side > 0.0).map(|column| div().flex_none().w(px(side)).pt(px(98.0)).child(column)),
            )
            .children(self.scroller().and_then(|scroller| page_scrollbar(&scroller, cx)))
            .child(self.form.clone())
    }
}

use std::cmp::Reverse;
use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use ferristube_account::Identity;
use ferristube_innertube::{ChannelBell, EditFailure, FoundChannel, LastUpload, SubscribeAction, YouTube};
use futures::FutureExt;
use futures::future::BoxFuture;
use gpui::prelude::*;
use gpui::{
    AnyElement, App, ClickEvent, Context, Div, Entity, FontWeight, ImageSource, Pixels, Point, SharedString, Stateful,
    Subscription, Window, div, px,
};
use jiff::civil::Date;
use jiff::{ToSpan, ZonedDateTime};

use super::cleaner::Cleaner;
use super::history::History;
use super::kind::{Change, Found, Kind};
use super::list_name::{ListName, grouped};
use super::menu::{Chip, Entry};
use super::table::Table;
use super::uploads::Uploads;
use super::videos::{chip, entries};
use crate::backend::Backend;
use crate::cards::{Subject, avatar};
use crate::form::focusable;
use crate::library::Subscriptions;
use crate::subscribe_button::{SubscribeButton, SubscribeEvent, bell_button};
use crate::theme::Theme;

pub struct Channels {
    sort: Sort,
    // In months.
    no_upload_for: Option<i32>,
    watched: Watched,
    pub uploads: Uploads,
    pub history: History,
    // What the rows of channels say that weren't seen in the history.
    unseen: SharedString,
    status: SharedString,
    // Of the channels whose bell was opened.
    bells: HashMap<SharedString, (Entity<SubscribeButton>, Subscription)>,
}

pub struct Channel {
    pub id: SharedString,
    name: SharedString,
    lowercase: String,
    avatar: Option<ImageSource>,
    subject: Subject,
    upload: Option<LastUpload>,
    upload_text: SharedString,
    watched: Option<Option<Date>>,
    watched_text: SharedString,
    bell: ChannelBell,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Sort {
    Name,
    OldestUpload,
    NewestUpload,
    LongestUnwatched,
    LastWatched,
}

const SORTS: [(Sort, &str); 5] = [
    (Sort::Name, "Name"),
    (Sort::OldestUpload, "Last upload, oldest first"),
    (Sort::NewestUpload, "Last upload, newest first"),
    (Sort::LongestUnwatched, "Last watched, oldest first"),
    (Sort::LastWatched, "Last watched, newest first"),
];

const NO_UPLOADS: [(Option<i32>, &str); 4] = [
    (None, "Any last upload"),
    (Some(6), "No upload for 6 months"),
    (Some(12), "No upload for 1 year"),
    (Some(24), "No upload for 2 years"),
];

#[derive(Clone, Copy, PartialEq, Eq)]
enum Watched {
    Any,
    // Not for this many months.
    NotFor(i32),
    NotInHistory,
}

const WATCHED: [(Watched, &str); 6] = [
    (Watched::Any, "Watched any time"),
    (Watched::NotFor(1), "Not watched for 1 month"),
    (Watched::NotFor(3), "Not watched for 3 months"),
    (Watched::NotFor(6), "Not watched for 6 months"),
    (Watched::NotFor(12), "Not watched for 1 year"),
    (Watched::NotInHistory, "Not in your history"),
];

fn day(date: Date) -> String {
    date.strftime("%-d %b %Y").to_string()
}

fn months_ago(months: i32) -> Date {
    let today = ZonedDateTime::now().date();
    today.checked_sub(months.months()).unwrap_or(today)
}

impl Channel {
    fn describe(&mut self, uploads: &Uploads, history: &History) {
        self.upload = uploads.get(&self.id);
        self.upload_text = match self.upload {
            Some(LastUpload::On(date)) => format!("Last upload {}", day(date)).into(),
            Some(LastUpload::Never) => "No public videos".into(),
            Some(LastUpload::NoFeed | LastUpload::NoAnswer) => "Last upload unknown".into(),
            None if uploads.is_running() => "Checking the last upload…".into(),
            None => "Last upload unknown".into(),
        };
        self.watched = history.get(&self.id);
        self.watched_text = match self.watched {
            Some(Some(date)) => format!("Last watched {}", day(date)).into(),
            Some(None) => "In your history".into(),
            None => SharedString::default(),
        };
    }
}

impl Channels {
    // For when more is known about uploads or the history.
    pub fn describe(this: &mut Cleaner<Self>, cx: &mut Context<Cleaner<Self>>) {
        let kind = &mut this.kind;
        kind.describe_status();
        kind.unseen = match kind.history.until {
            Some(until) => format!("Not in your history back to {}", day(until)).into(),
            None if kind.history.is_whole => "Not in your history".into(),
            None => SharedString::default(),
        };
        for line in &mut this.table.lines {
            line.row.describe(&kind.uploads, &kind.history);
        }
        // An open question is about the rows as they are.
        if this.has_question() {
            cx.notify();
        } else {
            this.arrange(cx);
        }
    }

    // How much is known about uploads and the history.
    pub fn describe_status(&mut self) {
        let read = self.history.until.map(|until| format!("back to {}", day(until)));
        let history = match (&read, self.history.has_failed, self.history.is_running(), self.history.is_whole) {
            (Some(read), true, ..) => format!("YouTube stopped sending your history, so it's only read {read}."),
            (None, true, ..) => "Your history didn't load.".into(),
            (Some(read), _, true, _) => format!("Reading your history: {read} so far."),
            (None, _, true, _) => "Reading your history…".into(),
            (Some(read), _, _, true) => format!("Your whole history is read, {read}."),
            (Some(read), ..) => format!("Your history is read {read}."),
            (None, _, _, true) => "Your history is empty.".into(),
            (None, ..) => {
                self.status = SharedString::default();
                return;
            }
        };
        let uploads = match (self.uploads.has_failed, self.uploads.is_running()) {
            (true, _) => " YouTube stopped answering about uploads, so some are unknown.",
            (_, true) => " Checking the last uploads…",
            _ => "",
        };
        let note = " Shorts don't count, because the history doesn't say whose they are.";
        self.status = format!("{history}{uploads}{note}").into();
    }

    fn open_bell(
        this: &mut Cleaner<Self>,
        id: &SharedString,
        position: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Cleaner<Self>>,
    ) {
        let Some(line) = this.table.lines.iter().find(|line| line.row.id == *id) else { return };
        let (name, bell) = (line.row.name.clone(), line.row.bell.clone());
        let button = cx.new(SubscribeButton::new);
        button.update(cx, |button, cx| {
            button.shrink();
            button.set(id.clone(), name, true, bell, cx);
            button.open_menu(position, window, cx);
        });
        let events = cx.subscribe(&button, |_, _, event, cx| {
            if let SubscribeEvent::Page(event) = event {
                cx.emit(event.clone());
            }
        });
        this.kind.bells.insert(id.clone(), (button, events));
        cx.notify();
    }

    fn render_bell(&self, row: &Channel, theme: &Theme, cx: &Context<Cleaner<Self>>) -> Option<Stateful<Div>> {
        // The row would open the channel.
        let place = div().id("bell").flex_none().on_click(|_, _, cx| cx.stop_propagation());
        if let Some((button, _)) = self.bells.get(&row.id) {
            return Some(place.child(button.clone()));
        }
        let id = row.id.clone();
        let open = cx.listener(move |this, event: &ClickEvent, window, cx| {
            Self::open_bell(this, &id, event.position(), window, cx);
        });
        (!row.bell.choices.is_empty()).then(|| place.child(bell_button(&row.bell, theme).on_click(open)))
    }

    fn start_checks(this: &mut Cleaner<Self>, cx: &mut Context<Cleaner<Self>>) {
        if this.is_on_screen() && this.is_complete() && !this.table.lines.is_empty() {
            Uploads::start(this, cx);
            History::start(this, cx);
        }
    }

    fn matches(&self, channel: &Channel, words: &[String]) -> bool {
        let has_no_upload = self.no_upload_for.is_none_or(|months| match channel.upload {
            Some(LastUpload::On(date)) => date <= months_ago(months),
            Some(LastUpload::Never) => true,
            _ => false,
        });
        let is_right_watched = match (self.watched, channel.watched) {
            (Watched::Any, _) => true,
            (Watched::NotFor(months), Some(day)) => day.is_some_and(|day| day <= months_ago(months)),
            // Only if the history was read that far.
            (Watched::NotFor(months), None) => self.history.until.is_some_and(|until| until <= months_ago(months)),
            (Watched::NotInHistory, watched) => {
                watched.is_none() && (self.history.until.is_some() || self.history.is_whole)
            }
        };
        has_no_upload && is_right_watched && words.iter().all(|word| channel.lowercase.contains(word))
    }
}

impl Kind for Channels {
    const LIST: ListName = ListName::Subscriptions;
    const ROW_HEIGHT: f32 = 64.0;
    const FILTER_HINT: &'static str = "Filter by name";
    // The website sends them one at a time too.
    const BATCH: usize = 1;
    const PAUSE: Duration = Duration::from_millis(1000);
    type Found = FoundChannel;
    type Row = Channel;
    type Key = String;

    fn new() -> Self {
        Self {
            sort: Sort::Name,
            no_upload_for: None,
            watched: Watched::Any,
            uploads: Uploads::default(),
            history: History::default(),
            unseen: SharedString::default(),
            status: SharedString::default(),
            bells: HashMap::new(),
        }
    }

    fn load(youtube: Arc<YouTube>, who: Identity, token: Option<String>) -> BoxFuture<'static, Found<FoundChannel>> {
        async move {
            let page = youtube.subscriptions(&who, token.as_deref()).await?;
            Ok((page.channels, page.next))
        }
        .boxed()
    }

    fn row(&self, found: FoundChannel) -> Channel {
        let id = SharedString::from(found.id);
        let mut channel = Channel {
            subject: Subject::Channel(id.clone(), None),
            id,
            lowercase: found.name.to_lowercase(),
            name: found.name.into(),
            avatar: found.avatar.map(Into::into),
            upload: None,
            upload_text: SharedString::default(),
            watched: None,
            watched_text: SharedString::default(),
            bell: found.subscription.map(|subscription| subscription.bell).unwrap_or_default(),
        };
        channel.describe(&self.uploads, &self.history);
        channel
    }

    fn remove(youtube: Arc<YouTube>, who: Identity, keys: Vec<String>) -> Change {
        change(youtube, who, keys, SubscribeAction::Unsubscribe)
    }

    fn put_back(youtube: Arc<YouTube>, who: Identity, ids: Vec<String>) -> Change {
        change(youtube, who, ids, SubscribeAction::Subscribe)
    }

    fn report(ids: Vec<SharedString>, is_in_list: bool, answer: &Result<(), EditFailure>, cx: &mut App) {
        for id in ids {
            Subscriptions::report(id, is_in_list, answer, cx);
        }
    }

    fn id(row: &Channel) -> &str {
        &row.id
    }

    fn key(row: &Channel) -> String {
        row.id.to_string()
    }

    fn name(row: &Channel) -> &SharedString {
        &row.name
    }

    fn subject(row: &Channel) -> &Subject {
        &row.subject
    }

    fn arrange(&mut self, table: &Table<Channel>, words: &[String]) -> Vec<usize> {
        let row = |place: &usize| &table.lines[*place].row;
        let mut places: Vec<_> = (0..table.lines.len()).filter(|place| self.matches(row(place), words)).collect();
        places.sort_by(|one, another| row(one).lowercase.cmp(&row(another).lowercase));
        let upload = |place: &usize| match row(place).upload {
            Some(LastUpload::On(date)) => Some(date),
            Some(LastUpload::Never) => Some(Date::MIN),
            _ => None,
        };
        // Those that weren't seen come before the oldest day that was read.
        let watched = |place: &usize| row(place).watched.unwrap_or(Some(Date::MIN));
        // What isn't known goes last.
        match self.sort {
            Sort::Name => {}
            Sort::OldestUpload => places.sort_by_key(|place| upload(place).unwrap_or(Date::MAX)),
            Sort::NewestUpload => places.sort_by_key(|place| Reverse(upload(place))),
            Sort::LongestUnwatched => places.sort_by_key(|place| watched(place).unwrap_or(Date::MAX)),
            Sort::LastWatched => places.sort_by_key(|place| Reverse(watched(place))),
        }
        places
    }

    fn chips(&self) -> Vec<Chip> {
        vec![
            chip("sort", &SORTS, self.sort, Sort::Name),
            chip("upload", &NO_UPLOADS, self.no_upload_for, None),
            chip("watched", &WATCHED, self.watched, Watched::Any),
        ]
    }

    fn entries(&self, chip: &'static str, _: &Table<Channel>) -> Vec<Entry<Self>> {
        match chip {
            "sort" => entries(&SORTS, self.sort, |this, sort| this.sort = sort),
            "upload" => entries(&NO_UPLOADS, self.no_upload_for, |this, months| this.no_upload_for = months),
            _ => entries(&WATCHED, self.watched, |this, watched| this.watched = watched),
        }
    }

    fn summary(&self, table: &Table<Channel>) -> String {
        let (all, shown) = (table.lines.len(), table.len());
        let all_text = ListName::Subscriptions.count(all);
        if shown == all { all_text } else { format!("{} of {all_text}", grouped(shown)) }
    }

    fn selection(table: &Table<Channel>) -> String {
        format!("{} selected", grouped(table.selected_count()))
    }

    fn render_row(&self, row: &Channel, theme: &Theme, cx: &Context<Cleaner<Self>>) -> Div {
        let watched = if row.watched.is_some() { &row.watched_text } else { &self.unseen };
        div()
            .flex()
            .items_center()
            .gap_4()
            .child(avatar(row.avatar.as_ref(), 40.0, theme))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(div().truncate().font_weight(FontWeight::MEDIUM).child(row.name.clone()))
                    .child(
                        div()
                            .flex()
                            .gap_1()
                            .text_size(px(12.0))
                            .line_height(px(18.0))
                            .text_color(theme.text_secondary)
                            .child(div().flex_none().child(row.upload_text.clone()))
                            .when(!watched.is_empty(), |line| {
                                line.child("•").child(div().min_w_0().truncate().child(watched.clone()))
                            }),
                    ),
            )
            .children(self.render_bell(row, theme, cx))
    }

    fn render_status(&self, theme: &Theme, cx: &Context<Cleaner<Self>>) -> Option<AnyElement> {
        if self.status.is_empty() {
            return None;
        }
        let retry = (self.history.has_failed || self.uploads.has_failed).then(|| {
            focusable("check-again", theme)
                .px_2()
                .rounded(px(4.0))
                .text_color(theme.link)
                .font_weight(FontWeight::MEDIUM)
                .hover(|style| style.underline())
                .child("Try again")
                .on_click(cx.listener(|this, _, _, cx| Self::start_checks(this, cx)))
        });
        let text = div().min_w_0().child(self.status.clone());
        let line = div().flex().items_center().gap_1().text_size(px(12.0)).line_height(px(18.0));
        Some(line.text_color(theme.text_secondary).child(text).children(retry).into_any_element())
    }

    fn on_show(this: &mut Cleaner<Self>, cx: &mut Context<Cleaner<Self>>) {
        Self::start_checks(this, cx);
    }

    fn on_hide(this: &mut Cleaner<Self>, cx: &mut Context<Cleaner<Self>>) {
        Uploads::stop(this, cx);
        History::stop(this, cx);
    }

    fn on_reload(&mut self) {
        self.bells.clear();
    }

    fn on_loaded(this: &mut Cleaner<Self>, cx: &mut Context<Cleaner<Self>>) {
        Self::start_checks(this, cx);
    }

    fn forget(&mut self, cx: &App) {
        self.uploads = Uploads::default();
        self.history = History::default();
        self.bells.clear();
        self.unseen = SharedString::default();
        self.status = SharedString::default();
        if !cx.global::<Backend>().youtube.account().is_signed_in() {
            History::delete(cx);
        }
    }
}

fn change(youtube: Arc<YouTube>, who: Identity, ids: Vec<String>, action: SubscribeAction) -> Change {
    async move {
        for id in &ids {
            youtube.change_subscription(&who, id, action).await?;
        }
        Ok(())
    }
    .boxed()
}

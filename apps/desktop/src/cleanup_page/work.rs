use std::collections::HashSet;
use std::path::PathBuf;
use std::time::Duration;

use ferristube_innertube::EditFailure;
use gpui::{App, Context, SharedString, Task};
use log::Level;

use super::cleaner::Cleaner;
use super::kind::{Change, Kind};
use super::list_name::{ListName, duration, grouped};
use super::receipt::{Item, Owner, Receipt, State};
use crate::backend::unless_offline;
use crate::navigation::PageEvent;
use crate::settings::Folders;

// About how long YouTube takes to answer.
const ANSWER_TIME: Duration = Duration::from_millis(400);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Direction {
    Remove,
    PutBack,
}

impl Direction {
    const fn before(self) -> State {
        match self {
            Self::Remove => State::InList,
            Self::PutBack => State::Removed,
        }
    }

    const fn after(self) -> State {
        match self {
            Self::Remove => State::Removed,
            Self::PutBack => State::InList,
        }
    }
}

pub struct Work {
    list: ListName,
    direction: Direction,
    pub text: SharedString,
    pub done: usize,
    pub total: usize,
    pub is_stopping: bool,
    _task: Task<()>,
}

impl Work {
    fn advance(&mut self, count: usize) {
        self.done += count;
        let doing = match (self.list, self.direction) {
            (ListName::WatchLater, Direction::Remove) => "Removing",
            (ListName::WatchLater, Direction::PutBack) => "Putting back",
            (ListName::Subscriptions, Direction::Remove) => "Unsubscribing",
            (ListName::Subscriptions, Direction::PutBack) => "Subscribing",
        };
        self.text = format!("{doing}: {} of {} done", grouped(self.done), grouped(self.total)).into();
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum End {
    Finished,
    Stopped,
    Refused,
    NoAnswer,
    // The list for undoing couldn't be written.
    NotSaved,
}

pub struct Report {
    pub text: SharedString,
    list: ListName,
    direction: Direction,
    end: End,
    receipt: Receipt,
    // Those items of the receipt that were to be changed.
    places: Vec<usize>,
}

impl Report {
    fn count(&self, state: State) -> usize {
        self.places.iter().filter(|place| self.receipt.items[**place].state == state).count()
    }

    pub fn is_failure(&self) -> bool {
        !matches!(self.end, End::Finished | End::Stopped)
    }

    pub fn is_unsure(&self) -> bool {
        self.count(State::Unsure) > 0
    }

    pub fn settle(&mut self, in_list: &HashSet<&str>) {
        if self.receipt.settle(in_list) {
            self.text = self.describe().into();
        }
    }

    fn describe(&self) -> String {
        let (changed, left) = (self.count(self.direction.after()), self.count(self.direction.before()));
        let unsure = self.count(State::Unsure);
        let done = match (self.list, self.direction, changed) {
            (ListName::WatchLater, Direction::Remove, 0) => "Nothing was removed.".into(),
            (ListName::WatchLater, Direction::PutBack, 0) => "Nothing was put back.".into(),
            (ListName::Subscriptions, Direction::Remove, 0) => "You weren't unsubscribed from any channel.".into(),
            (ListName::Subscriptions, Direction::PutBack, 0) => "You weren't subscribed to any channel again.".into(),
            (ListName::WatchLater, Direction::Remove, _) => format!("Removed {}.", self.list.count(changed)),
            (ListName::WatchLater, Direction::PutBack, _) => {
                format!("Put {} back, at the end of the list.", self.list.count(changed))
            }
            (ListName::Subscriptions, Direction::Remove, _) => {
                format!("Unsubscribed from {}.", self.list.count(changed))
            }
            (ListName::Subscriptions, Direction::PutBack, _) => {
                format!("Subscribed to {} again.", self.list.count(changed))
            }
        };
        let why = match self.end {
            End::Finished => "",
            End::Stopped => "Stopped. ",
            End::Refused => "YouTube refused to go on. ",
            End::NoAnswer => "YouTube didn't answer, so FerrisTube stopped. ",
            End::NotSaved => "FerrisTube couldn't save the list for undoing this, so it stopped. ",
        };
        let mut text = format!("{why}{done}");
        if left > 0 && changed + unsure > 0 {
            let not = if left == 1 { "wasn't" } else { "weren't" };
            let changed = match (self.list, self.direction) {
                (ListName::WatchLater, Direction::Remove) => "removed",
                (ListName::WatchLater, Direction::PutBack) => "put back",
                (ListName::Subscriptions, _) => "changed",
            };
            text += &format!(" {} {not} {changed}.", grouped(left));
        }
        if unsure > 0 {
            text += &format!(" {} may or may not have changed: reload the list to find out.", grouped(unsure));
        }
        text
    }
}

pub fn receipts_folder(cx: &App) -> PathBuf {
    cx.global::<Folders>().settings.with_file_name("cleanup")
}

// "about 2 minutes", if it takes long enough to be worth saying.
pub fn estimate<K: Kind>(count: usize) -> Option<String> {
    let requests = u32::try_from(count.div_ceil(K::BATCH)).ok()?;
    let seconds = ((K::PAUSE + ANSWER_TIME) * requests).as_secs();
    (seconds >= 20).then(|| format!("about {}", if seconds < 60 { "a minute".into() } else { duration(seconds) }))
}

impl<K: Kind> Cleaner<K> {
    pub fn is_working(&self) -> bool {
        self.work.is_some()
    }

    pub fn stop_work(&mut self, cx: &mut Context<Self>) {
        if let Some(work) = &mut self.work {
            work.is_stopping = true;
            cx.notify();
        }
    }

    pub(super) fn remove_selected(&mut self, cx: &mut Context<Self>) {
        let Some(who) = self.who.clone().filter(|_| self.can_change()) else { return };
        let Some(owner) = Owner::current(self.backend.youtube.account()) else { return };
        let item = |row: &K::Row| Item {
            id: K::id(row).to_owned(),
            name: K::name(row).to_string(),
            can_return: K::can_return(row),
            state: State::InList,
        };
        let (items, keys): (Vec<_>, Vec<_>) = self.table.selected().map(|row| (item(row), K::key(row))).unzip();
        if items.is_empty() {
            return;
        }
        let places = (0..items.len()).collect();
        let youtube = self.backend.youtube.clone();
        let change = move |_: &Receipt, batch: &[usize]| {
            K::remove(youtube.clone(), who.clone(), batch.iter().map(|place| keys[*place].clone()).collect())
        };
        self.start(Direction::Remove, Receipt::new(owner, K::LIST, items), places, change, cx);
    }

    pub(super) fn undo(&mut self, cx: &mut Context<Self>) {
        let Some(who) = self.who.clone().filter(|_| self.can_change()) else { return };
        let Some(at) = self.undoable() else { return };
        let receipt = self.receipts.remove(at);
        let places = receipt.returnable().map(|(place, _)| place).collect();
        let youtube = self.backend.youtube.clone();
        let change = move |receipt: &Receipt, batch: &[usize]| {
            let ids = batch.iter().map(|place| receipt.items[*place].id.clone()).collect();
            K::put_back(youtube.clone(), who.clone(), ids)
        };
        self.start(Direction::PutBack, receipt, places, change, cx);
    }

    // Which of the receipts "Undo" is about: the newest one that has something to put back.
    pub(super) fn undoable(&self) -> Option<usize> {
        self.receipts.iter().position(|receipt| receipt.returnable().next().is_some())
    }

    fn describe_undo(&mut self) {
        let Some(receipt) = self.undoable().map(|at| &self.receipts[at]) else {
            self.undo_text = SharedString::default();
            return;
        };
        let (count, day) = (K::LIST.count(receipt.returnable().count()), receipt.day());
        self.undo_text = match K::LIST {
            ListName::WatchLater => format!("{count} removed on {day}").into(),
            ListName::Subscriptions => format!("Unsubscribed from {count} on {day}").into(),
        };
    }

    fn start(
        &mut self,
        direction: Direction,
        mut receipt: Receipt,
        places: Vec<usize>,
        change: impl Fn(&Receipt, &[usize]) -> Change + 'static,
        cx: &mut Context<Self>,
    ) {
        let (backend, folder) = (self.backend.clone(), receipts_folder(cx));
        let total = places.len();
        let task = cx.spawn(async move |this, cx| {
            let save = |receipt: &Receipt| {
                let (receipt, folder) = (receipt.clone(), folder.clone());
                backend.run_blocking(move || receipt.save(&folder))
            };
            let mut end = End::Finished;
            for (index, batch) in places.chunks(K::BATCH).enumerate() {
                if index > 0 {
                    cx.background_executor().timer(K::PAUSE).await;
                }
                match this.read_with(cx, |this, _| this.work.as_ref().is_some_and(|work| work.is_stopping)) {
                    Ok(false) => {}
                    Ok(true) => {
                        end = End::Stopped;
                        break;
                    }
                    Err(_) => return,
                }
                // Written down before it's sent, so that a crash in between isn't forgotten.
                receipt.mark(batch, State::Unsure);
                if let Err(error) = save(&receipt).await {
                    log::error!("what is about to be removed wasn't written down: {error:#}");
                    receipt.mark(batch, direction.before());
                    end = End::NotSaved;
                    break;
                }
                let request = change(&receipt, batch);
                let answer = backend.run(async move { Ok(request.await) }).await;
                let answer = answer.unwrap_or_else(|error| Err(EditFailure::Unclear(error)));
                let ids = batch.iter().map(|place| receipt.items[*place].id.clone().into()).collect();
                cx.update(|cx| K::report(ids, direction == Direction::PutBack, &answer, cx));
                match answer {
                    Ok(()) => receipt.mark(batch, direction.after()),
                    Err(failure) => {
                        log::error!("cleaning up stopped: {failure}");
                        let is_refused = matches!(failure, EditFailure::Refused(_));
                        if is_refused {
                            receipt.mark(batch, direction.before());
                        }
                        end = if is_refused { End::Refused } else { End::NoAnswer };
                        break;
                    }
                }
                let changed: HashSet<&str> = batch.iter().map(|place| receipt.items[*place].id.as_str()).collect();
                let updated = this.update(cx, |this, cx| {
                    if let Some(work) = &mut this.work {
                        work.advance(batch.len());
                    }
                    if direction == Direction::Remove {
                        this.table.retain(|row| !changed.contains(K::id(row)));
                        this.summarize();
                    }
                    cx.notify();
                });
                if updated.is_err() {
                    return;
                }
            }
            let saved = if receipt.is_spent() {
                let (receipt, folder) = (receipt.clone(), folder.clone());
                backend.run_blocking(move || receipt.delete(&folder)).await
            } else {
                save(&receipt).await
            };
            if let Err(error) = saved {
                log::warn!("a list of removed items wasn't saved: {error:#}");
            }
            let mut report = Report { text: SharedString::default(), list: K::LIST, direction, end, receipt, places };
            report.text = report.describe().into();
            let _ = this.update(cx, |this, cx| this.finish(report, cx));
        });
        self.report = None;
        let text = SharedString::default();
        let mut work = Work { list: K::LIST, direction, text, done: 0, total, is_stopping: false, _task: task };
        work.advance(0);
        self.work = Some(work);
        self.is_shifted = true;
        self.describe_undo();
        cx.notify();
    }

    fn finish(&mut self, report: Report, cx: &mut Context<Self>) {
        self.work = None;
        if !self.is_on_screen() {
            cx.emit(PageEvent::Notice(report.text.clone()));
        }
        if !report.receipt.is_spent() {
            self.receipts.insert(0, report.receipt.clone());
        }
        self.describe_undo();
        let has_returned = report.direction == Direction::PutBack && report.count(State::InList) > 0;
        self.report = Some(report);
        if has_returned {
            self.reload(cx);
        }
        cx.notify();
    }

    // With the whole list there, what was left unsure is certain.
    pub(super) fn settle(&mut self, cx: &Context<Self>) {
        let in_list: HashSet<&str> = self.table.lines.iter().map(|line| K::id(&line.row)).collect();
        let settled: Vec<_> =
            self.receipts.iter_mut().filter_map(|receipt| receipt.settle(&in_list).then(|| receipt.clone())).collect();
        if let Some(report) = &mut self.report {
            report.settle(&in_list);
        }
        self.describe_undo();
        if settled.is_empty() {
            return;
        }
        let folder = receipts_folder(cx);
        let saved = self.backend.run_blocking(move || settled.iter().try_for_each(|receipt| receipt.save(&folder)));
        self.backend.finish(saved);
    }

    // Reads what was removed earlier, also before the last start.
    pub(super) fn load_receipts(&mut self, cx: &mut Context<Self>) {
        let Some(owner) = Owner::current(self.backend.youtube.account()) else { return };
        let folder = receipts_folder(cx);
        let receipts = self.backend.run_blocking(move || Receipt::load_all(&folder, &owner, K::LIST));
        self.receipts_load = Some(cx.spawn(async move |this, cx| {
            let receipts = receipts.await;
            let _ = this.update(cx, |this, cx| {
                match receipts {
                    Ok(receipts) => this.receipts = receipts,
                    Err(error) => log::log!(
                        unless_offline(&error, Level::Error),
                        "the lists of removed items didn't load: {error:#}"
                    ),
                }
                if this.is_complete() {
                    this.settle(cx);
                }
                this.describe_undo();
                cx.notify();
            });
        }));
    }
}

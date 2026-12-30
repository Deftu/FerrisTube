use std::sync::Arc;
use std::time::Duration;

use anyhow::Result;
use ferristube_account::Identity;
use ferristube_innertube::{EditFailure, YouTube};
use futures::future::BoxFuture;
use gpui::{AnyElement, App, Context, Div, SharedString};

use super::cleaner::Cleaner;
use super::list_name::ListName;
use super::menu::{Chip, Entry};
use super::table::Table;
use crate::cards::Subject;
use crate::theme::Theme;

pub type Change = BoxFuture<'static, Result<(), EditFailure>>;

// A page of a list, and the token of the next one.
pub type Found<T> = Result<(Vec<T>, Option<String>)>;

// What is different between cleaning Watch later and cleaning the subscriptions.
pub trait Kind: Sized + 'static {
    const LIST: ListName;
    const ROW_HEIGHT: f32;
    const FILTER_HINT: &'static str;
    // How many are changed with one request, and the rest between two of them.
    const BATCH: usize;
    const PAUSE: Duration;
    type Found: Send + 'static;
    type Row: 'static;
    type Key: Clone + Send + 'static;

    fn new() -> Self;
    fn load(youtube: Arc<YouTube>, who: Identity, token: Option<String>) -> BoxFuture<'static, Found<Self::Found>>;
    fn row(&self, found: Self::Found) -> Self::Row;
    fn remove(youtube: Arc<YouTube>, who: Identity, keys: Vec<Self::Key>) -> Change;
    fn put_back(youtube: Arc<YouTube>, who: Identity, ids: Vec<String>) -> Change;
    // For the other pages. `is_in_list` is what was asked for.
    fn report(ids: Vec<SharedString>, is_in_list: bool, answer: &Result<(), EditFailure>, cx: &mut App);

    fn id(row: &Self::Row) -> &str;
    fn key(row: &Self::Row) -> Self::Key;
    fn name(row: &Self::Row) -> &SharedString;
    fn subject(row: &Self::Row) -> &Subject;
    fn can_return(_: &Self::Row) -> bool {
        true
    }

    // The places of what to show, in order. `words` are lowercase.
    fn arrange(&mut self, table: &Table<Self::Row>, words: &[String]) -> Vec<usize>;
    fn chips(&self) -> Vec<Chip>;
    fn entries(&self, chip: &'static str, table: &Table<Self::Row>) -> Vec<Entry<Self>>;
    fn summary(&self, table: &Table<Self::Row>) -> String;
    fn selection(table: &Table<Self::Row>) -> String;
    fn render_row(&self, row: &Self::Row, theme: &Theme, cx: &Context<Cleaner<Self>>) -> Div;

    fn render_status(&self, _: &Theme, _: &Context<Cleaner<Self>>) -> Option<AnyElement> {
        None
    }
    fn on_show(_: &mut Cleaner<Self>, _: &mut Context<Cleaner<Self>>) {}
    fn on_hide(_: &mut Cleaner<Self>, _: &mut Context<Cleaner<Self>>) {}
    fn on_reload(&mut self) {}
    fn on_loaded(_: &mut Cleaner<Self>, _: &mut Context<Cleaner<Self>>) {}
    fn forget(&mut self, _: &App) {}
}

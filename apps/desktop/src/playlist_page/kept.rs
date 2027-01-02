use std::mem::{replace, take};

use ferristube_account::Identity;
use ferristube_innertube::{Chip, HiddenVideos};
use gpui::{App, Context, ListState, ScrollHandle};

use super::header::Header;
use super::row::Row;
use super::{PlaylistPage, new_list};
use crate::library::changes_of_playlist;
use crate::shelf::{Filling, HasShelf};

// A playlist as somebody left it, for when they come back.
pub(super) struct Kept {
    id: String,
    who: Option<Identity>,
    params: Option<String>,
    header: Header,
    rows: Vec<Row>,
    list: ListState,
    panel: ScrollHandle,
    next: Option<String>,
    is_description_open: bool,
    seen_changes: u64,
    removed: usize,
    marked_order: Option<usize>,
    filters: Vec<Chip>,
    filter: Option<usize>,
    hidden: Option<HiddenVideos>,
}

impl HasShelf for PlaylistPage {
    fn filling(&self, _: &App) -> Filling {
        self.kept.filling(|_| true)
    }

    fn drop_page(&mut self, used: u64, _: &mut Context<Self>) {
        self.kept.drop_page(used);
    }
}

impl PlaylistPage {
    // Goes before another playlist takes the page.
    pub(super) fn keep(&mut self) {
        let is_loading = self.rows.is_empty() && self.load.is_some();
        if is_loading || self.is_changing() || self.has_added {
            return;
        }
        let Some(header) = self.header.take() else { return };
        // The new ones are for the page that comes.
        let list = replace(&mut self.list, new_list());
        let kept = Kept {
            id: self.id.clone(),
            who: self.who.take(),
            params: self.params.take(),
            header,
            rows: take(&mut self.rows),
            list,
            panel: take(&mut self.panel),
            next: self.next.take(),
            is_description_open: self.is_description_open,
            seen_changes: self.seen_changes,
            removed: self.removed,
            marked_order: self.marked_order,
            filters: take(&mut self.filters),
            filter: self.filter,
            hidden: self.hidden.take(),
        };
        self.kept.take(|other| other.id == kept.id);
        self.kept.push(kept);
    }

    // Unless the playlist has changed meanwhile.
    pub(super) fn take_kept(&mut self, cx: &mut Context<Self>) {
        let Some(kept) = self.kept.take(|kept| kept.id == self.id) else { return };
        if kept.seen_changes != changes_of_playlist(&self.id, cx) {
            return;
        }
        self.who = kept.who;
        self.params = kept.params;
        self.header = Some(kept.header);
        self.rows = kept.rows;
        self.list = kept.list;
        self.panel = kept.panel;
        self.next = kept.next;
        self.is_description_open = kept.is_description_open;
        self.seen_changes = kept.seen_changes;
        self.removed = kept.removed;
        self.marked_order = kept.marked_order;
        self.filters = kept.filters;
        self.filter = kept.filter;
        self.hidden = kept.hidden;
    }
}

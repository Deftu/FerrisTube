use std::rc::Rc;

use ferristube_backend::{Word, word};
use ferristube_innertube::{DetailsChange, PlaylistAction, Question};
use ferristube_text as text;
use ferristube_ui::icons::Icon;
use gpui::{App, Context, Window};

use super::PlaylistPage;
use super::changes::{PLAYLIST, Step};
use crate::destination::PageEvent;
use crate::own_playlists::{Request, Wish, Words};
use crate::playlist_form::edit_playlist;
use crate::report::report;
use crate::shared_page::page_entries;
use crate::sheet::{Act, Entry, Menu};

impl PlaylistPage {
    fn acts(cx: &Context<Self>, act: impl Fn(&mut Self, &mut Window, &mut Context<Self>) + 'static) -> Act {
        let this = cx.weak_entity();
        Rc::new(move |window: &mut Window, cx: &mut App| {
            let _ = this.update(cx, |this, cx| act(this, window, cx));
        })
    }

    pub(super) fn edit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(header) = self.header.as_ref().filter(|_| !self.is_leaving()) else { return };
        let this = cx.weak_entity();
        let on_change = move |change: DetailsChange, cx: &mut App| {
            let _ = this.update(cx, |this, cx| {
                this.change(Step::Details(change.clone()), Request::Details(change), PLAYLIST, cx);
            });
        };
        edit_playlist(header.title.clone(), header.rights.privacy, Rc::new(on_change), window, cx);
    }

    // `question` comes first, in a sheet that takes the place of the one that was pressed.
    fn asks(question: Question, icon: Icon, act: Act, cx: &Context<Self>) -> Act {
        Self::acts(cx, move |_, window, cx| {
            let (question, act) = (question.clone(), act.clone());
            cx.defer_in(window, move |_, _, cx| {
                let entries = vec![Entry::new(icon, question.answer, act)];
                let note = (!question.lines.is_empty()).then(|| question.lines.join(" ").into());
                cx.emit(PageEvent::Menu(Menu { title: Some(question.title.into()), note, entries, ..Menu::default() }));
            });
        })
    }

    fn entry_for(other: &PlaylistAction, cx: &Context<Self>) -> Entry {
        let edit = other.edit.clone();
        let act = Self::acts(cx, move |this, _, cx| {
            this.change(Step::Reload, Request::Edit(edit.clone()), PLAYLIST, cx);
        });
        let act = match other.question.clone() {
            Some(question) => Self::asks(question, Icon::Check, act, cx),
            None => act,
        };
        Entry::new(Icon::Playlist, other.label.clone(), act)
    }

    pub(super) fn open_menu(&mut self, cx: &mut Context<Self>) {
        let title = self.header.as_ref().map(|header| header.title.clone()).unwrap_or_default();
        let mut entries = Vec::with_capacity(8);
        let rights = self.header.as_ref().map(|header| &header.rights).filter(|_| !self.is_leaving());
        if let Some(rights) = rights.filter(|_| self.who.is_some()) {
            if rights.can_edit {
                entries.push(Entry::new(Icon::Edit, text::playlist::EDIT.get(), Self::acts(cx, Self::edit)));
            }
            entries.extend(rights.others.iter().map(|other| Self::entry_for(other, cx)));
        }
        // Nobody else can open the other two.
        if !["WL", "LL"].contains(&self.id.as_str()) {
            entries.extend(page_entries(&title, format!("https://www.youtube.com/playlist?list={}", self.id), cx));
        }
        // Only there where YouTube offers it to this person.
        if let Some(form) = rights.and_then(|rights| rights.report.as_ref()?.form.clone()) {
            let act = move |_: &mut Window, cx: &mut App| report(form.clone(), cx);
            entries.push(Entry::new(Icon::ReportHistory, word(Word::Report, cx), Rc::new(act)));
        }
        if rights.is_some_and(|rights| rights.delete.is_some()) && self.who.is_some() {
            let delete = Self::acts(cx, |this, _, cx| {
                let title = this.header.as_ref().map(|header| header.title.clone()).unwrap_or_default();
                let success = Some(text::playlist::deleted(&title).into());
                let words = Words { wish: Wish::Delete, success };
                if !this.is_leaving() {
                    this.change(Step::Delete, Request::Delete, words, cx);
                }
            });
            // YouTube's own words are for a wider screen.
            let question = Question {
                title: text::playlist::DELETE_QUESTION.get().into(),
                lines: vec![text::playlist::DELETE_QUESTION_DETAIL.get().into()],
                answer: text::playlist::DELETE_BUTTON.get().into(),
            };
            entries.push(Entry::new(
                Icon::Delete,
                text::playlist::DELETE.get(),
                Self::asks(question, Icon::Delete, delete, cx),
            ));
        }
        cx.emit(PageEvent::Menu(Menu { title: Some(title), entries, ..Menu::default() }));
    }

    pub(super) fn open_orders(&mut self, cx: &mut Context<Self>) {
        let Some(header) = &self.header else { return };
        let entries = header.rights.orders.iter().enumerate().map(|(index, order)| {
            let is_on = self.is_order(index, order.is_selected);
            Entry::choice(order.name.clone(), is_on, Self::acts(cx, move |this, _, cx| this.sort(index, cx)))
        });
        let entries = entries.collect();
        cx.emit(PageEvent::Menu(Menu { title: Some(word(Word::SortBy, cx)), entries, ..Menu::default() }));
    }

    // What can be done to the playlist is about the row itself, which may have another place by the time it's chosen.
    fn row_entry(
        icon: Icon,
        label: String,
        set_id: &str,
        act: fn(&mut Self, usize, &mut Context<Self>),
        cx: &Context<Self>,
    ) -> Entry {
        let set_id = set_id.to_owned();
        let act = Self::acts(cx, move |this, _, cx| {
            if let Some(index) = this.position(&set_id) {
                act(this, index, cx);
            }
        });
        Entry::new(icon, label, act)
    }

    pub(super) fn offer_row(&mut self, index: usize, cx: &mut Context<Self>) {
        let (Some(row), Some(header)) = (self.rows.get(index), &self.header) else { return };
        let mut entries = Vec::with_capacity(4);
        if let Some(set_id) = row.edits.set_id.as_deref().filter(|_| !self.is_leaving()) {
            let last = self.rows.len() - 1;
            if self.can_reorder() && index > 0 {
                let act: fn(&mut Self, usize, &mut Context<Self>) = |this, index, cx| this.move_to(index, 0, cx);
                entries.push(Self::row_entry(Icon::MoveToTop, text::playlist::TO_TOP.get().into(), set_id, act, cx));
            }
            // While more has to load, nobody knows which video is the last one.
            if self.can_reorder() && index < last && self.next.is_none() {
                let act: fn(&mut Self, usize, &mut Context<Self>) =
                    |this, index, cx| this.move_to(index, this.rows.len() - 1, cx);
                entries.push(Self::row_entry(
                    Icon::MoveToBottom,
                    text::playlist::TO_BOTTOM.get().into(),
                    set_id,
                    act,
                    cx,
                ));
            }
            for other in row.edits.others.iter().filter(|_| self.who.is_some()) {
                let request = Request::Edit(other.edit.clone());
                let act = Self::acts(cx, move |this, _, cx| this.change(Step::Reload, request.clone(), PLAYLIST, cx));
                entries.push(Entry::new(Icon::Playlist, other.label.clone(), act));
            }
            if self.can_remove(index) {
                let label = text::playlist::remove_from(&header.title);
                entries.push(Self::row_entry(Icon::Delete, label, set_id, Self::remove, cx));
            }
        }
        if !row.video.is_unavailable {
            cx.emit(PageEvent::OfferWith(row.video.clone(), entries));
        } else if !entries.is_empty() {
            cx.emit(PageEvent::Menu(Menu { title: Some(row.video.title.clone()), entries, ..Menu::default() }));
        }
    }
}

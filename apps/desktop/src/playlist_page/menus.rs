use std::iter;

use ferristube_innertube::{OrderChange, PlaylistEdit, Question};
use gpui::{App, Context, Pixels, Point, Window};

use super::PlaylistPage;
use super::add_videos::AddVideos;
use super::changes::{Request, Step, Words};
use crate::context_menu::Action;
use crate::extensions::Extensions;
use crate::icons::Icon;
use crate::navigation::{PageEvent, Place};
use crate::page_menu::MenuEntry;
use crate::playlist_form::Details;
use crate::queue::{Queued, Spot};
use crate::share_dialog::Shared;

const SITE: &str = "https://www.youtube.com";

const PLAYLIST: Words = Words { subject: "playlist", done: "changed", success: None };
const MOVED: Words = Words { subject: "video", done: "moved", success: None };

impl PlaylistPage {
    pub(super) fn edit_details(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(header) = &self.header else { return };
        let details = Details {
            title: header.title.to_string(),
            description: header.rights.description.clone(),
            privacy: header.rights.privacy,
        };
        self.form.update(cx, |form, cx| form.edit(details, window, cx));
    }

    pub(super) fn open_page_menu(&mut self, position: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(header) = &self.header else { return };
        let others = header
            .rights
            .others
            .iter()
            .map(|other| {
                let other = other.clone();
                MenuEntry::new(
                    Icon::Playlist,
                    other.label.clone(),
                    acts(cx, move |this, window, cx| {
                        let request = Request::Edit(other.edit.clone());
                        match other.question.clone() {
                            Some(question) => this.ask(question, Step::Reload, request, PLAYLIST, window, cx),
                            None => this.change(Step::Reload, request, PLAYLIST, cx),
                        }
                    }),
                )
            })
            .collect();
        let [copy, open] = self.link_entries(self.url(), cx);
        // The Share button does the same.
        let links = (!self.can_share()).then_some(copy).into_iter().chain([open]).collect();
        let delete = header.rights.delete.as_ref().map(|question| {
            let question = if question.title.is_empty() { delete_question(&header.title) } else { question.clone() };
            MenuEntry::new(
                Icon::Delete,
                "Delete playlist",
                acts(cx, move |this, window, cx| {
                    let title = this.title().unwrap_or_default().to_owned();
                    let success = Some(format!("Deleted {title}"));
                    let words = Words { subject: "playlist", done: "deleted", success };
                    this.ask(question.clone(), Step::Delete, Request::Delete, words, window, cx);
                }),
            )
        });
        let add = header.rights.can_edit.then(|| {
            let act = |this: &mut Self, window: &mut Window, cx: &mut Context<Self>| {
                this.add.update(cx, |add: &mut AddVideos, cx| add.open(window, cx));
            };
            MenuEntry::new(Icon::Add, "Add videos", acts(cx, act))
        });
        let report = header.rights.report.as_ref().map(|report| {
            let (form, url) = (report.form.clone(), self.url());
            let act = move |this: &mut Self, _: &mut Window, cx: &mut Context<Self>| {
                cx.emit(match form.clone() {
                    Some(form) => PageEvent::Act(Action::Report(form)),
                    None if this.who.is_none() => PageEvent::Notice("Sign in to report this playlist.".into()),
                    None => PageEvent::Act(Action::OpenInBrowser(url.clone())),
                });
            };
            MenuEntry::new(Icon::ReportHistory, report.label.clone(), acts(cx, act))
        });
        let shuffle = header
            .shuffle
            .is_some()
            .then(|| MenuEntry::new(Icon::Shuffle, "Shuffle", acts(cx, |this, _, cx| this.shuffle(cx))));
        let entries = in_groups([
            shuffle.into_iter().chain(add).collect(),
            links,
            others,
            report.into_iter().chain(delete).collect(),
        ]);
        self.menu.update(cx, |menu, cx| menu.open(position, entries, window, cx));
    }

    fn url(&self) -> String {
        format!("{SITE}/playlist?list={}", self.id)
    }

    pub(super) fn share(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let shared = Shared::playlist(&self.id);
        self.share.update(cx, |share, cx| share.open(shared, window, cx));
        cx.notify();
    }

    pub(super) fn add_video(&mut self, video_id: &str, title: &str, cx: &mut Context<Self>) {
        let words = Words { subject: "video", done: "added", success: Some(format!("Added {title}")) };
        self.change(Step::Add(video_id.to_owned()), Request::Edit(PlaylistEdit::add(&self.id, video_id)), words, cx);
    }

    // Only once the window is closed, because the page starts from its top again.
    pub(super) fn show_added(&mut self, cx: &mut Context<Self>) {
        if self.has_added && !self.add.read(cx).is_open() && !self.is_adding() {
            self.reload(cx);
        }
    }

    pub(super) fn is_sharing(&self, cx: &App) -> bool {
        self.share.read(cx).is_open() || self.add.read(cx).is_open()
    }

    // Nobody else can open the other two.
    pub(super) fn can_share(&self) -> bool {
        !["WL", "LL"].contains(&self.id.as_str())
    }

    pub(super) fn set_saved(&mut self, is_saved: bool, cx: &mut Context<Self>) {
        if self.who.is_none() {
            return cx.emit(PageEvent::Notice("Sign in to save this playlist.".into()));
        }
        let (done, success) = if is_saved {
            ("saved", "Saved to Library")
        } else {
            ("removed from your Library", "Removed from Library")
        };
        let words = Words { subject: "playlist", done, success: Some(success.into()) };
        self.change(Step::Library(is_saved), Request::Library(is_saved), words, cx);
    }

    fn ask(
        &mut self,
        question: Question,
        step: Step,
        request: Request,
        words: Words,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (this, visit) = (cx.weak_entity(), self.visit);
        let act = move |_: &mut Window, cx: &mut App| {
            let _ = this.update(cx, |this, cx| {
                // Another playlist may be here by now.
                if this.visit == visit {
                    this.change(step.clone(), request.clone(), words.clone(), cx);
                }
            });
        };
        self.confirm.update(cx, |confirm, cx| confirm.ask(question, act, window, cx));
    }

    pub(super) fn open_order_menu(&mut self, position: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(header) = &self.header else { return };
        let entries = header.rights.orders.iter().enumerate().map(|(index, order)| {
            let is_on = self.is_order(index, order.is_selected);
            let choose = acts(cx, move |this, _, cx| this.sort(index, cx));
            MenuEntry::choice(order.name.clone(), is_on, choose)
        });
        let entries = entries.collect();
        self.menu.update(cx, |menu, cx| menu.open(position, entries, window, cx));
    }

    pub(super) fn is_order(&self, index: usize, is_selected: bool) -> bool {
        self.marked_order.map_or(is_selected, |marked| marked == index)
    }

    fn sort(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(order) = self.header.as_ref().and_then(|header| header.rights.orders.get(index)) else { return };
        if self.is_order(index, order.is_selected) {
            return;
        }
        match order.change.clone() {
            OrderChange::Edit(edit) => {
                let words = Words { subject: "playlist", done: "sorted", success: None };
                self.change(Step::Sort(index), Request::Edit(edit), words, cx);
            }
            OrderChange::View(params) => {
                self.params = Some(params);
                self.reload(cx);
            }
        }
    }

    pub(super) fn open_row_menu(
        &mut self,
        index: usize,
        position: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (Some(row), Some(header)) = (self.rows.get(index), &self.header) else { return };
        let (video, edits) = (&row.video, &row.edits);
        let queued = Queued { video_id: video.video_id.clone(), facts: Some(video.facts.clone()) };
        let id = video.video_id.to_string();
        let act = |action: Action| acts(cx, move |_: &mut Self, _, cx| cx.emit(PageEvent::Act(action.clone())));
        let play = vec![
            MenuEntry::new(Icon::PlayNext, "Play next", act(Action::Queue(queued.clone(), Spot::Next))),
            MenuEntry::new(Icon::AddToQueue, "Add to queue", act(Action::Queue(queued, Spot::End))),
        ];
        let mut save = vec![MenuEntry::new(Icon::Save, "Save to playlist", {
            let id = id.clone();
            acts(cx, move |this: &mut Self, _, cx| this.save_to_playlist(id.clone(), position, cx))
        })];
        if self.id != "WL" {
            let act = act(Action::SaveToWatchLater(id.clone()));
            save.push(MenuEntry::new(Icon::WatchLater, "Save to Watch later", act));
        }
        let mut edit = Vec::new();
        if self.can_reorder(row) || (self.filter.is_none() && edits.to_top.is_some()) {
            let label = edits.to_top.as_ref().map_or("Move to top", |edit| edit.label.as_str()).to_owned();
            edit.push(self.row_entry(Icon::MoveToTop, label, index, Self::move_to_top, cx));
        }
        if self.last_id(index).is_some() {
            let label = edits.to_bottom.as_ref().map_or("Move to bottom", |edit| edit.label.as_str()).to_owned();
            edit.push(self.row_entry(Icon::MoveToBottom, label, index, Self::move_to_bottom, cx));
        }
        for other in &edits.others {
            let request = Request::Edit(other.edit.clone());
            let change = acts(cx, move |this: &mut Self, _, cx| {
                this.change(Step::Reload, request.clone(), PLAYLIST, cx);
            });
            edit.push(MenuEntry::new(Icon::Playlist, other.label.clone(), change));
        }
        if self.can_remove(index) {
            let label = edits.remove.as_ref().map(|remove| remove.label.clone());
            let label = label.unwrap_or_else(|| format!("Remove from {}", header.title));
            edit.push(self.row_entry(Icon::Delete, label, index, Self::remove, cx));
        }
        let [_, open] = self.link_entries(format!("{SITE}/watch?v={id}"), cx);
        let share = MenuEntry::new(Icon::Share, "Share", act(Action::Share(Shared::video(&id, None, None))));
        let channel = video.channel_id.as_ref().map(|channel| {
            MenuEntry::new(Icon::Account, "Go to channel", act(Action::Go(Place::channel(channel.to_string()))))
        });
        let links = iter::once(share).chain(channel).chain([open]).collect();
        let hide = video.channel_id.clone().filter(|_| Extensions::can_hide_channels(cx)).map(|id| {
            let name = video.channel.clone().unwrap_or_else(|| id.clone());
            MenuEntry::new(Icon::VisibilityOff, "Hide this channel", act(Action::HideChannel { id, name }))
        });
        let entries = in_groups([play, save, edit, links, hide.into_iter().collect()]);
        self.focused = index;
        self.menu.update(cx, |menu, cx| menu.open(position, entries, window, cx));
    }

    // About the video itself, which may have another place by the time it's chosen.
    fn row_entry(
        &self,
        icon: Icon,
        label: String,
        index: usize,
        act: fn(&mut Self, usize, &mut Context<Self>),
        cx: &Context<Self>,
    ) -> MenuEntry {
        let set_id = self.rows[index].edits.set_id.clone();
        let act = acts(cx, move |this: &mut Self, _, cx| {
            if let Some(index) = set_id.as_ref().and_then(|set_id| this.position(set_id)) {
                act(this, index, cx);
            }
        });
        MenuEntry::new(icon, label, act)
    }

    fn link_entries(&self, url: String, cx: &Context<Self>) -> [MenuEntry; 2] {
        let copy = Action::Copy { text: url.clone(), notice: "Link copied" };
        let entry = |icon, label, action: Action| {
            MenuEntry::new(icon, label, acts(cx, move |_: &mut Self, _, cx| cx.emit(PageEvent::Act(action.clone()))))
        };
        [entry(Icon::Copy, "Copy link", copy), entry(Icon::External, "Open in browser", Action::OpenInBrowser(url))]
    }

    pub(super) fn can_remove(&self, index: usize) -> bool {
        let can_remove = self.header.as_ref().is_some_and(|header| header.rights.can_remove);
        self.rows.get(index).is_some_and(|row| row.edits.set_id.is_some() && (row.edits.remove.is_some() || can_remove))
    }

    pub(super) fn remove(&mut self, index: usize, cx: &mut Context<Self>) {
        if !self.can_remove(index) {
            return;
        }
        let (edits, id) = (&self.rows[index].edits, &self.id);
        let Some(set_id) = edits.set_id.clone() else { return };
        let edit = edits.remove.as_ref().map(|remove| remove.edit.clone());
        let edit = edit.unwrap_or_else(|| PlaylistEdit::remove(id, &set_id));
        let words = Words { subject: "video", done: "removed", success: None };
        self.change(Step::Remove(set_id), Request::Edit(edit), words, cx);
    }

    pub(super) fn move_to_top(&mut self, index: usize, cx: &mut Context<Self>) {
        self.move_to(index, 0, cx);
    }

    // To another place among the loaded ones.
    pub(super) fn move_to(&mut self, from: usize, to: usize, cx: &mut Context<Self>) {
        let id = |index: usize| self.rows.get(index).and_then(|row| row.edits.set_id.clone());
        let Some(set_id) = id(from).filter(|_| from != to) else { return };
        let site = self.rows[from].edits.to_top.as_ref().map(|top| top.edit.clone());
        let (after, edit) = if to == 0 {
            let Some(first) = id(0) else { return };
            // YouTube's own command is about the video that was the first one when the page loaded.
            let site = site.filter(|edit| edit.next() == Some(&first));
            (None, site.unwrap_or_else(|| PlaylistEdit::move_before(&self.id, &set_id, &first)))
        } else {
            let Some(previous) = id(if to > from { to } else { to - 1 }) else { return };
            let edit = PlaylistEdit::move_after(&self.id, &set_id, &previous);
            (Some(previous), edit)
        };
        self.change(Step::Move { set_id, after }, Request::Edit(edit), MOVED, cx);
    }

    // The video at the very end of the playlist, if that is known.
    fn last_id(&self, index: usize) -> Option<String> {
        let row = self.rows.get(index).filter(|_| self.filter.is_none())?;
        if self.next.is_none() {
            return self.rows.last()?.edits.set_id.clone().filter(|_| self.can_reorder(row));
        }
        self.moved_to_end.clone().or_else(|| row.edits.to_bottom.as_ref()?.edit.previous().map(str::to_owned))
    }

    fn move_to_bottom(&mut self, index: usize, cx: &mut Context<Self>) {
        let (Some(last), Some(set_id)) = (self.last_id(index), self.rows[index].edits.set_id.clone()) else { return };
        if last == set_id {
            return;
        }
        let site = self.rows[index].edits.to_bottom.as_ref().map(|bottom| bottom.edit.clone());
        let edit = site.filter(|edit| edit.previous() == Some(&last));
        let edit = edit.unwrap_or_else(|| PlaylistEdit::move_after(&self.id, &set_id, &last));
        self.moved_to_end = Some(set_id.clone());
        self.change(Step::MoveToEnd(set_id), Request::Edit(edit), MOVED, cx);
    }

    fn save_to_playlist(&mut self, video_id: String, position: Point<Pixels>, cx: &mut Context<Self>) {
        if self.backend.youtube.account().is_signed_in() {
            self.save_position = position;
            self.save.update(cx, |save, cx| save.open(video_id, cx));
            cx.notify();
        } else {
            cx.emit(PageEvent::Notice("Sign in to save videos to a playlist.".into()));
        }
    }
}

// With a line between the groups that aren't empty.
fn in_groups(groups: impl IntoIterator<Item = Vec<MenuEntry>>) -> Vec<MenuEntry> {
    let groups = groups.into_iter().flat_map(|group| {
        group.into_iter().enumerate().map(|(index, entry)| if index == 0 { entry.starting_group() } else { entry })
    });
    groups.collect()
}

fn acts(
    cx: &Context<PlaylistPage>,
    act: impl Fn(&mut PlaylistPage, &mut Window, &mut Context<PlaylistPage>) + 'static,
) -> impl Fn(&mut Window, &mut App) + 'static {
    let act = cx.listener(move |this, _: &(), window, cx| act(this, window, cx));
    move |window, cx| act(&(), window, cx)
}

// In the website's words, for when its answer doesn't have them.
fn delete_question(title: &str) -> Question {
    Question {
        title: "Delete playlist".into(),
        lines: vec![
            format!("Are you sure you want to delete {title}?"),
            "Note: Deleting playlists is a permanent action and cannot be undone.".into(),
        ],
        answer: "Delete".into(),
    }
}

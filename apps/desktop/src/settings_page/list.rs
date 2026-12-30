use ferristube_extension::{Added, Entries, Entry, Info, Kind, MAX_ENTRY_LENGTH, Options};
use ferristube_innertube::{PageLink, page_link};
use gpui::prelude::*;
use gpui::{App, Context, Div, FocusHandle, KeyDownEvent, SharedString, Subscription, Task, Window, div, px};

use super::buttons::{button, submit};
use super::field::Field;
use super::rows::{row, small};
use super::{OptionId, SettingsPage};
use crate::backend::Backend;
use crate::extensions::Extensions;
use crate::form::focusable;
use crate::icons::Icon;
use crate::settings::Settings;
use crate::text_input::{Edited, TextInput};
use crate::theme::Theme;
use crate::tooltip::tooltip;

const SHOWN: usize = 5;
// The first ids belong to the parts above the entries.
const FIRST_ENTRY: usize = 10;
const CHANNEL_ID_LENGTH: usize = 24;

// An option that holds things the user adds one by one.
pub struct List {
    info: &'static Info,
    option: &'static str,
    of: Entries,
    pub field: Field,
    // The newest first.
    rows: Vec<Row>,
    // "Show all 12"
    more: Option<SharedString>,
    is_expanded: bool,
    problem: Option<&'static str>,
    // Finds out which channel a link or handle leads to.
    lookup: Option<Task<()>>,
    _edits: Subscription,
}

struct Row {
    entry: Entry,
    label: SharedString,
    note: Option<&'static str>,
    remove_label: SharedString,
    remove: FocusHandle,
}

#[derive(Clone, Copy)]
pub struct ListRow {
    pub info: &'static Info,
    pub id: &'static str,
    pub name: &'static str,
    pub description: Option<&'static str>,
    pub is_active: bool,
}

enum Typed {
    Entry(String),
    // An id, or what follows youtube.com/ in the address.
    Channel(String),
    Problem(&'static str),
}

impl List {
    pub fn all(info: &'static Info, cx: &mut Context<SettingsPage>) -> Vec<Self> {
        let lists = info.options.iter().filter_map(|option| match option.kind {
            Kind::List { of, hint } => Some((option.id, of, hint)),
            _ => None,
        });
        lists.map(|(option, of, hint)| Self::new(info, option, of, hint, cx)).collect()
    }

    fn new(
        info: &'static Info,
        option: &'static str,
        of: Entries,
        hint: &'static str,
        cx: &mut Context<SettingsPage>,
    ) -> Self {
        let input = cx.new(|cx| TextInput::new(hint, cx));
        let field = Field::new(input, cx);
        let id = (info.id, option);
        let edits = cx.subscribe(&field.input, move |this, _, _: &Edited, cx| {
            if let Some(list) = this.list_mut(id) {
                list.problem = None;
                list.lookup = None;
            }
            cx.notify();
        });
        let mut list = Self {
            info,
            option,
            of,
            field,
            rows: Vec::new(),
            more: None,
            is_expanded: false,
            problem: None,
            lookup: None,
            _edits: edits,
        };
        list.refresh(cx);
        list
    }

    pub fn extension(&self) -> &'static str {
        self.info.id
    }

    // Entries can come from elsewhere too.
    pub fn refresh(&mut self, cx: &App) {
        let unchanged = Options::default();
        let saved = cx.global::<Settings>().extensions.get(self.info.id);
        let options = saved.map_or(&unchanged, |choices| &choices.options);
        if options.list(self.info, self.option).eq(self.rows.iter().rev().map(|row| &row.entry)) {
            return;
        }
        self.rows = options.list(self.info, self.option).map(|entry| Row::new(entry, self.of, cx)).collect();
        self.rows.reverse();
        self.more = (self.rows.len() > SHOWN).then(|| format!("Show all {}", self.rows.len()).into());
    }

    fn shown(&self) -> &[Row] {
        let count = if self.is_expanded { self.rows.len() } else { SHOWN.min(self.rows.len()) };
        &self.rows[..count]
    }
}

impl Row {
    fn new(entry: &Entry, of: Entries, cx: &App) -> Self {
        let label = entry.name.as_ref().unwrap_or(&entry.text);
        Self {
            label: label.clone().into(),
            note: (of == Entries::Channels && entry.name.is_none()).then_some("Every channel with this name"),
            remove_label: format!("Remove {label}").into(),
            remove: cx.focus_handle().tab_index(0).tab_stop(true),
            entry: entry.clone(),
        }
    }
}

impl Typed {
    fn read(text: &str, of: Entries) -> Self {
        let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
        if of == Entries::Channels {
            match page_link(&text) {
                Some(PageLink::Channel(address)) => return Self::Channel(address),
                Some(_) => return Self::Problem("That link doesn't go to a channel."),
                None if is_link(&text) => return Self::Problem("That link doesn't go to a channel."),
                None if is_handle(&text) || is_channel_id(&text) => return Self::Channel(text),
                None => {}
            }
        }
        if text.chars().count() > MAX_ENTRY_LENGTH {
            return Self::Problem("That's too long. Keep it under 100 characters.");
        }
        Self::Entry(text)
    }
}

impl SettingsPage {
    fn list(&self, id: OptionId) -> Option<&List> {
        self.lists.iter().find(|list| (list.info.id, list.option) == id)
    }

    fn list_mut(&mut self, id: OptionId) -> Option<&mut List> {
        self.lists.iter_mut().find(|list| (list.info.id, list.option) == id)
    }

    // Whether there was one to focus.
    pub(super) fn focus_list(&self, id: OptionId, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let list = self.list(id);
        if let Some(list) = list {
            list.field.focus(window, cx);
        }
        list.is_some()
    }

    fn submit_entry(&mut self, id: OptionId, cx: &mut Context<Self>) {
        let Some(list) = self.list_mut(id).filter(|list| list.lookup.is_none() && list.field.has_text(cx)) else {
            return;
        };
        match Typed::read(list.field.input.read(cx).text(), list.of) {
            Typed::Entry(text) => self.add_entry(id, Entry { text, name: None }, cx),
            Typed::Problem(problem) => list.problem = Some(problem),
            Typed::Channel(address) => {
                let youtube = cx.global::<Backend>().youtube.clone();
                let page = cx.global::<Backend>().run(async move { youtube.channel(&address, None).await });
                list.problem = None;
                list.lookup = Some(cx.spawn(async move |this, cx| {
                    let page = page.await.inspect_err(|error| log::warn!("no channel to hide: {error:#}")).ok();
                    let entry = page.filter(|page| !page.name.is_empty());
                    let entry = entry.map(|page| Entry { text: page.id, name: Some(page.name) });
                    let _ = this.update(cx, |this, cx| {
                        let Some(list) = this.list_mut(id) else { return };
                        list.lookup = None;
                        match entry {
                            Some(entry) => this.add_entry(id, entry, cx),
                            None => {
                                list.problem = Some("Couldn't find that channel. Check the link and your connection.");
                            }
                        }
                        cx.notify();
                    });
                }));
            }
        }
        cx.notify();
    }

    fn add_entry(&mut self, id: OptionId, entry: Entry, cx: &mut Context<Self>) {
        let Some(list) = self.list_mut(id) else { return };
        let mut added = Added::Yes;
        Extensions::change(list.info, |choices| added = choices.options.add(list.info, list.option, entry), cx);
        match added {
            Added::Yes => {
                cx.global::<Settings>().save(cx);
                list.refresh(cx);
                list.field.clear(cx);
            }
            Added::WasThere => list.problem = Some("That's already on the list."),
            Added::IsFull => list.problem = Some("The list is full. Remove something first."),
        }
    }

    fn remove_entry(&mut self, id: OptionId, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(list) = self.list_mut(id) else { return };
        let Some(Row { entry, .. }) = list.rows.get(index) else { return };
        Extensions::change(list.info, |choices| choices.options.remove(list.info, list.option, entry), cx);
        cx.global::<Settings>().save(cx);
        list.problem = None;
        list.refresh(cx);
        // So that the keyboard can go on from here.
        match list.shown().get(index).or(list.shown().last()) {
            Some(row) => window.focus(&row.remove, cx),
            None => list.field.focus(window, cx),
        }
        cx.notify();
    }

    fn show_all(&mut self, id: OptionId, window: &mut Window, cx: &mut Context<Self>) {
        let Some(list) = self.list_mut(id) else { return };
        list.is_expanded = true;
        if let Some(row) = list.rows.get(SHOWN) {
            window.focus(&row.remove, cx);
        }
        cx.notify();
    }

    pub(super) fn render_list(
        &self,
        shown: ListRow,
        theme: &Theme,
        window: &Window,
        cx: &Context<Self>,
    ) -> Option<Div> {
        let ListRow { info, id: option, name, description, is_active } = shown;
        let id = (info.id, option);
        let list = self.list(id)?;
        let is_ready = list.field.has_text(cx) && list.lookup.is_none();
        let add = submit((option, 2_usize), "Add", is_ready, is_active, theme);
        let field = div()
            .px_4()
            .pb_3()
            .flex()
            .items_center()
            .gap_2()
            .on_key_down(cx.listener(move |this, event: &KeyDownEvent, window, cx| {
                let is_typing = this.list(id).is_some_and(|list| list.field.is_focused(window, cx));
                if is_typing && event.keystroke.key == "enter" && !event.keystroke.modifiers.modified() {
                    this.submit_entry(id, cx);
                    cx.stop_propagation();
                }
            }))
            .child(
                list.field
                    .view(is_active, theme, window, cx)
                    .flex_1()
                    .px_4()
                    .child(div().flex_1().min_w_0().h_full().child(list.field.input.clone())),
            )
            .child(if is_ready {
                add.on_click(cx.listener(move |this, _, window, cx| {
                    this.submit_entry(id, cx);
                    this.focus_list(id, window, cx);
                }))
            } else {
                add
            });
        let head = div().relative().child(row((option, 1_usize), name, description, theme)).child(field);
        let message = list.lookup.as_ref().map(|_| "Looking for the channel…").or(list.problem);
        let more = list.more.clone().filter(|_| !list.is_expanded).map(|more| {
            div().px_4().pb_3().pt_1().flex().child(
                button((option, 3_usize), more, theme)
                    .tab_stop(is_active)
                    .on_click(cx.listener(move |this, _, window, cx| this.show_all(id, window, cx))),
            )
        });
        let rows = list.shown().iter().enumerate();
        Some(
            div()
                .child(self.marked(head, option, theme, cx))
                .children(message.map(|message| small(message, theme).px_4().pb_3().text_color(theme.text)))
                .children(rows.map(|(index, row)| render_entry(id, index, row, is_active, theme, cx)))
                .children(more)
                .when(!list.rows.is_empty(), |list| list.pb_1()),
        )
    }
}

fn render_entry(
    id: OptionId,
    index: usize,
    row: &Row,
    is_active: bool,
    theme: &Theme,
    cx: &Context<SettingsPage>,
) -> Div {
    let hover = theme.chip;
    let remove = focusable((id.1, FIRST_ENTRY + index), theme)
        .track_focus(&row.remove.clone().tab_stop(is_active))
        .aria_label(row.remove_label.clone())
        .flex_none()
        .size(px(36.0))
        .flex()
        .items_center()
        .justify_center()
        .rounded_full()
        .hover(move |style| style.bg(hover))
        .tooltip(tooltip("Remove"))
        .child(Icon::Close.view(20.0, theme.text_secondary))
        .on_click(cx.listener(move |this, _, window, cx| this.remove_entry(id, index, window, cx)));
    div()
        .min_h(px(44.0))
        .pl_4()
        .pr(px(14.0))
        .flex()
        .items_center()
        .gap_2()
        .child(
            div()
                .flex_1()
                .min_w_0()
                .child(div().truncate().child(row.label.clone()))
                .children(row.note.map(|note| small(note, theme))),
        )
        .child(remove)
}

fn is_link(text: &str) -> bool {
    let text = text.to_ascii_lowercase();
    text.contains("://")
        || ["www.", "youtube.com", "m.youtube.com", "youtu.be"].iter().any(|start| text.starts_with(start))
}

fn is_handle(text: &str) -> bool {
    text.strip_prefix('@').is_some_and(|name| !name.is_empty() && !name.contains([' ', '/']))
}

fn is_channel_id(text: &str) -> bool {
    text.len() == CHANNEL_ID_LENGTH
        && text.starts_with("UC")
        && text.bytes().all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
}

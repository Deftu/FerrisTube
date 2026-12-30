use std::sync::Arc;

use ferristube_innertube::{ChatAction, ChatDeed, ChatItem, ChatItemKind, ChatMenuEntry, EditFailure, Question};
use gpui::prelude::*;
use gpui::{App, ClickEvent, ClipboardItem, Context, Div, Pixels, Point, SharedString, Stateful, Window, div, px};

use super::{ChatPanel, ChatPanelEvent};
use crate::form::reachable;
use crate::icons::Icon;
use crate::page_menu::MenuEntry;
use crate::theme::Theme;
use crate::tooltip::tooltip;

const MORE: f32 = 28.0;
pub const ROW: &str = "chat-row";

fn icon(name: &str) -> Icon {
    match name {
        "FLAG" => Icon::ReportHistory,
        "BLOCK_USER" => Icon::NotInterested,
        "DELETE" => Icon::Delete,
        "KEEP" | "KEEP_OFF" => Icon::Pin,
        "HOURGLASS" => Icon::SleepTimer,
        "REMOVE_CIRCLE" | "ADD_CIRCLE" => Icon::VisibilityOff,
        "ADD_MODERATOR" | "REMOVE_MODERATOR" => Icon::Moderator,
        _ => Icon::MoreHorizontal,
    }
}

// What someone wrote, without the rest of a card.
fn words(item: &ChatItem) -> Option<String> {
    let text = match &item.kind {
        ChatItemKind::Message(text) | ChatItemKind::SuperChat { message: text, .. } => text,
        ChatItemKind::Member { message, .. } => message.as_ref()?,
        _ => return None,
    };
    Some(text.plain()).filter(|text| !text.trim().is_empty())
}

pub fn has_menu(item: &ChatItem) -> bool {
    item.menu.is_some() || words(item).is_some()
}

impl ChatPanel {
    pub(super) fn render_more(item: &Arc<ChatItem>, theme: &Theme, cx: &Context<Self>) -> Stateful<Div> {
        let (hover, item) = (theme.chip_hover, item.clone());
        reachable(div().id("chat-item-more"), theme.text)
            .absolute()
            .top_0()
            .right_1()
            .size(px(MORE))
            .flex()
            .items_center()
            .justify_center()
            .rounded_full()
            .cursor_pointer()
            .invisible()
            .group_hover(ROW, |style| style.visible())
            .bg(theme.background)
            .hover(move |style| style.bg(hover))
            .aria_label("More actions")
            .tooltip(tooltip("More actions"))
            .child(Icon::More.view(20.0, theme.text))
            .on_click(cx.listener(move |this, event: &ClickEvent, window, cx| {
                cx.stop_propagation();
                this.open_item_menu(&item, event.position(), window, cx);
            }))
    }

    // YouTube is asked for the menu of each message once it opens. Without an account, it has none.
    pub(super) fn open_item_menu(
        &mut self,
        item: &Arc<ChatItem>,
        position: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let youtube = self.backend.youtube.clone();
        let who = self.line.as_ref().and_then(|line| line.who.clone());
        let Some((link, who)) = item.menu.clone().zip(who) else {
            return self.show_item_menu(item, Vec::new(), position, window, cx);
        };
        let entries = self.backend.run(async move { youtube.chat_menu(&who, &link).await });
        let item = item.clone();
        self.menu_load = Some(cx.spawn_in(window, async move |this, cx| {
            let entries = entries.await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.menu_load = None;
                let entries = entries.unwrap_or_else(|error| {
                    log::warn!("{error:#}");
                    Vec::new()
                });
                this.show_item_menu(&item, entries, position, window, cx);
            });
        }));
    }

    fn show_item_menu(
        &mut self,
        item: &ChatItem,
        entries: Vec<ChatMenuEntry>,
        position: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let copy = words(item).map(|text| {
            let act = cx.listener(move |_, _: &(), _, cx| {
                cx.write_to_clipboard(ClipboardItem::new_string(text.clone()));
                cx.emit(ChatPanelEvent::Notice("Text copied".into()));
            });
            MenuEntry::new(Icon::Copy, "Copy text", move |window, cx| act(&(), window, cx))
        });
        let entries = entries.into_iter().map(|entry| {
            let (icon, label) = (icon(&entry.icon), entry.label.clone());
            let act = cx.listener(move |this, _: &(), window, cx| this.choose_deed(&entry, window, cx));
            MenuEntry::new(icon, label, move |window, cx| act(&(), window, cx))
        });
        let entries: Vec<_> = copy.into_iter().chain(entries).collect();
        if entries.is_empty() {
            cx.emit(ChatPanelEvent::Notice("YouTube has no menu for this message.".into()));
        }
        self.menu.update(cx, |menu, cx| menu.open(position, entries, window, cx));
    }

    fn choose_deed(&mut self, entry: &ChatMenuEntry, window: &mut Window, cx: &mut Context<Self>) {
        let action = match &entry.deed {
            ChatDeed::Report(form) => return cx.emit(ChatPanelEvent::Report(form.clone())),
            ChatDeed::Act(action) => action.clone(),
        };
        match entry.question.clone() {
            Some(question) => self.ask(question, action, window, cx),
            None => self.act(action, cx),
        }
    }

    fn ask(&self, question: Question, action: ChatAction, window: &mut Window, cx: &mut Context<Self>) {
        let this = cx.weak_entity();
        let act = move |_: &mut Window, cx: &mut App| {
            let _ = this.update(cx, |this, cx| this.act(action.clone(), cx));
        };
        self.confirm.update(cx, |confirm, cx| confirm.ask(question, act, window, cx));
    }

    fn act(&self, action: ChatAction, cx: &Context<Self>) {
        let Some(who) = self.line.as_ref().and_then(|line| line.who.clone()) else { return };
        let youtube = self.backend.youtube.clone();
        let sent = self.backend.run(async move { Ok(youtube.act_in_chat(&who, &action).await) });
        cx.spawn(async move |this, cx| {
            let result = sent.await.unwrap_or_else(|error| Err(EditFailure::Unclear(error)));
            let _ = this.update(cx, |this, cx| {
                let notice: SharedString = match result {
                    Ok(events) => {
                        let paint = this.paint(cx);
                        this.shown.show(events.into_iter(), &paint);
                        cx.notify();
                        "Done".into()
                    }
                    Err(failure) => {
                        log::warn!("{failure}");
                        match failure {
                            EditFailure::Refused(_) => "That didn't work. Try again.".into(),
                            EditFailure::Unclear(_) => {
                                "YouTube didn't answer, so it's unclear whether that worked.".into()
                            }
                        }
                    }
                };
                cx.emit(ChatPanelEvent::Notice(notice));
            });
        })
        .detach();
    }

    // Of the chat itself.
    pub(super) fn open_menu(&mut self, position: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let mut entries = Vec::new();
        let mut add = |icon, label: SharedString, act: fn(&mut Self, &mut Context<Self>)| {
            let act = cx.listener(move |this, _: &(), _, cx| act(this, cx));
            entries.push(MenuEntry::new(icon, label, move |window, cx| act(&(), window, cx)));
        };
        if let Some(people) = &self.people {
            add(Icon::People, people.title.clone(), |this, cx| this.show_people(true, cx));
        }
        if !self.is_replay() {
            let label = if self.shows_times { "Hide timestamps" } else { "Show timestamps" };
            add(Icon::History, label.into(), Self::toggle_times);
        }
        if !self.is_popped {
            add(Icon::PictureInPicture, "Pop out chat".into(), |_, cx| cx.emit(ChatPanelEvent::PopOut));
        }
        self.menu.update(cx, |menu, cx| menu.open(position, entries, window, cx));
    }

    pub(super) fn show_people(&mut self, is_shown: bool, cx: &mut Context<Self>) {
        self.shows_people = is_shown;
        cx.notify();
    }

    fn toggle_times(&mut self, cx: &mut Context<Self>) {
        self.shows_times = !self.shows_times;
        let paint = self.paint(cx);
        self.shown.repaint(&paint);
        cx.notify();
    }
}

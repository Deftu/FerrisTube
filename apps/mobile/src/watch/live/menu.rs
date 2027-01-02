use std::rc::Rc;
use std::sync::Arc;

use ferristube_backend::unless_offline;
use ferristube_innertube::{ChatAction, ChatDeed, ChatItem, ChatMenuEntry, EditFailure};
use ferristube_text as text;
use ferristube_ui::chat::{menu_icon, words};
use ferristube_ui::icons::Icon;
use gpui::{App, ClipboardItem, Context, SharedString, Window};
use log::Level;

use super::{LiveChat, LiveChatEvent};
use crate::report::report;
use crate::sheet::{Act, Entry, Menu};

impl LiveChat {
    pub(super) fn act(cx: &Context<Self>, act: impl Fn(&mut Self, &mut Context<Self>) + 'static) -> Act {
        let this = cx.weak_entity();
        Rc::new(move |_: &mut Window, cx: &mut App| {
            let _ = this.update(cx, |this, cx| act(this, cx));
        })
    }

    pub(super) fn say(text: impl Into<SharedString>, cx: &mut Context<Self>) {
        cx.emit(LiveChatEvent::Say(text.into()));
    }

    // YouTube is asked for the menu of each message once it opens. Without an account, it has none.
    pub(super) fn offer(&mut self, item: &Arc<ChatItem>, cx: &mut Context<Self>) {
        let youtube = self.backend.youtube.clone();
        let who = youtube.account().identity();
        let Some((link, who)) = item.menu.clone().zip(who) else { return Self::show_menu(item, Vec::new(), cx) };
        let entries = self.backend.run(async move { youtube.chat_menu(&who, &link).await });
        let item = item.clone();
        self.menu_load = Some(cx.spawn(async move |this, cx| {
            let entries = entries.await.unwrap_or_else(|error| {
                log::log!(unless_offline(&error, Level::Warn), "the menu of a chat message didn't load: {error:#}");
                Vec::new()
            });
            let _ = this.update(cx, |this, cx| {
                // Whoever has closed the chat meanwhile wants no menu any more.
                if this.is_seen {
                    Self::show_menu(&item, entries, cx);
                }
            });
        }));
    }

    fn show_menu(item: &ChatItem, found: Vec<ChatMenuEntry>, cx: &mut Context<Self>) {
        let copy = words(item).map(|text| {
            let copy = Self::act(cx, move |_, cx| {
                cx.write_to_clipboard(ClipboardItem::new_string(text.clone()));
                Self::say(text::chat::TEXT_COPIED.get(), cx);
            });
            Entry::new(Icon::Copy, text::chat::COPY_TEXT.get(), copy)
        });
        let mut entries: Vec<_> = copy.into_iter().collect();
        for entry in found {
            let (icon, label) = (menu_icon(&entry.icon), entry.label.clone());
            entries.push(Entry::new(icon, label, Self::act(cx, move |this, cx| this.choose(&entry, cx))));
        }
        if !entries.is_empty() {
            let title = item.author.as_ref().map(|author| author.name.clone().into());
            cx.emit(LiveChatEvent::Menu(Menu { title, entries, ..Menu::default() }));
        }
    }

    fn choose(&mut self, entry: &ChatMenuEntry, cx: &mut Context<Self>) {
        let action = match &entry.deed {
            ChatDeed::Report(form) => return report(form.clone(), cx),
            ChatDeed::Act(action) => action.clone(),
        };
        let Some(question) = &entry.question else { return self.do_it(action, cx) };
        let note = Some(question.lines.join(" ")).filter(|note| !note.is_empty());
        let act = Self::act(cx, move |this, cx| this.do_it(action.clone(), cx));
        cx.emit(LiveChatEvent::Menu(Menu {
            title: Some(question.title.clone().into()),
            note: note.map(Into::into),
            entries: vec![Entry::new(menu_icon(&entry.icon), question.answer.clone(), act)],
            ..Menu::default()
        }));
    }

    fn do_it(&self, action: ChatAction, cx: &Context<Self>) {
        let youtube = self.backend.youtube.clone();
        let Some(who) = youtube.account().identity() else { return };
        let sent = self.backend.run(async move { Ok(youtube.act_in_chat(&who, &action).await) });
        let id = self.video_id.clone();
        cx.spawn(async move |this, cx| {
            let answer = sent.await.unwrap_or_else(|error| Err(EditFailure::Unclear(error)));
            let _ = this.update(cx, |this, cx| match answer {
                Ok(events) => {
                    if this.video_id == id {
                        let paint = Self::paint(cx);
                        this.shown.show(events.into_iter(), &paint);
                        cx.notify();
                    }
                    Self::say(text::chat::DONE.get(), cx);
                }
                Err(failure) => Self::say_failure(&failure, cx),
            });
        })
        .detach();
    }

    pub(super) fn say_failure(failure: &EditFailure, cx: &mut Context<Self>) {
        log::warn!("something in the chat didn't change: {failure}");
        match failure {
            EditFailure::Refused(_) => Self::say(text::chat::NOT_DONE.get(), cx),
            EditFailure::Unclear(_) => Self::say(text::phone::NO_ANSWER.get(), cx),
        }
    }
}

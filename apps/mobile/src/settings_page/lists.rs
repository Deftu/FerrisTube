use ferristube_backend::{Backend, Typed};
use ferristube_extension::{Added, Entries, Entry, Info, Kind};
use ferristube_tidy::INFO as TIDY;
use ferristube_ui::text_input::{Edited, TextInput};
use gpui::prelude::*;
use gpui::{Autocapitalize, Context, Entity, Subscription, Task, TextInputAction, TextInputConfiguration, Window};

use super::SettingsPage;
use crate::tools::Tools;

// The fields for what is added one by one.
pub struct Lists(Vec<List>);

struct List {
    option: &'static str,
    of: Entries,
    field: Entity<TextInput>,
    problem: Option<&'static str>,
    // Finds out which channel a link or handle leads to.
    lookup: Option<Task<()>>,
    _edits: Subscription,
}

impl Lists {
    pub fn new(cx: &mut Context<SettingsPage>) -> Self {
        let lists = TIDY.options.iter().filter_map(|option| match option.kind {
            Kind::List { of, hint } => Some(List::new(option.id, of, hint, cx)),
            _ => None,
        });
        Self(lists.collect())
    }

    fn of(&mut self, option: &str) -> Option<&mut List> {
        self.0.iter_mut().find(|list| list.option == option)
    }
}

impl List {
    fn new(option: &'static str, of: Entries, hint: &'static str, cx: &mut Context<SettingsPage>) -> Self {
        let keyboard = TextInputConfiguration {
            autocorrect: false,
            suggestions: false,
            autocapitalize: Autocapitalize::None,
            input_action: TextInputAction::Done,
        };
        let field = cx.new(|cx| TextInput::new(hint, cx).with_keyboard(keyboard));
        let edits = cx.subscribe(&field, move |this, _, _: &Edited, cx| {
            if let Some(list) = this.lists.of(option) {
                list.problem = None;
                list.lookup = None;
            }
            cx.notify();
        });
        Self { option, of, field, problem: None, lookup: None, _edits: edits }
    }
}

impl SettingsPage {
    pub(super) fn field(&self, option: &str) -> Option<Entity<TextInput>> {
        self.lists.0.iter().find(|list| list.option == option).map(|list| list.field.clone())
    }

    pub(super) fn problem(&self, option: &str) -> Option<&'static str> {
        self.lists.0.iter().find(|list| list.option == option)?.problem
    }

    pub(super) fn submit(&mut self, option: &'static str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(list) = self.lists.of(option).filter(|list| list.lookup.is_none()) else { return };
        let text = list.field.read(cx).text().clone();
        if text.trim().is_empty() {
            return;
        }
        window.blur(cx);
        match Typed::read(&text, list.of) {
            Typed::Entry(text) => self.keep(&TIDY, option, Entry { text, name: None }, cx),
            Typed::Problem(problem) => list.problem = Some(problem),
            Typed::Channel(address) => {
                let youtube = cx.global::<Backend>().youtube.clone();
                let page = cx.global::<Backend>().run(async move { youtube.channel(&address, None).await });
                list.lookup = Some(cx.spawn(async move |this, cx| {
                    let page = page.await.inspect_err(|error| log::warn!("no channel to hide: {error:#}")).ok();
                    let entry = page.filter(|page| !page.name.is_empty());
                    let entry = entry.map(|page| Entry { text: page.id, name: Some(page.name) });
                    let _ = this.update(cx, |this, cx| {
                        if let Some(list) = this.lists.of(option) {
                            list.lookup = None;
                        }
                        match entry {
                            Some(entry) => this.keep(&TIDY, option, entry, cx),
                            None => this.refuse(option, "Channel not found"),
                        }
                        cx.notify();
                    });
                }));
            }
        }
        cx.notify();
    }

    fn refuse(&mut self, option: &str, problem: &'static str) {
        if let Some(list) = self.lists.of(option) {
            list.problem = Some(problem);
        }
    }

    fn keep(&mut self, info: &'static Info, option: &'static str, entry: Entry, cx: &mut Context<Self>) {
        let mut added = Added::Yes;
        Tools::change(info, |choices| added = choices.options.add(info, option, entry), cx);
        match added {
            Added::Yes => {
                if let Some(field) = self.field(option) {
                    field.update(cx, |field, cx| field.set_text("", cx));
                }
                cx.refresh_windows();
            }
            Added::WasThere => self.refuse(option, "Already there"),
            Added::IsFull => self.refuse(option, "The list is full"),
        }
    }
}

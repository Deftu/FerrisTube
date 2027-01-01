use std::rc::Rc;

use ferristube_backend::{Backend, unless_offline};
use ferristube_innertube::LocaleChoice;
use ferristube_ui::theme::Theme;
use gpui::prelude::*;
use gpui::{App, Context, Div, Stateful, Window};
use log::Level;

use super::SettingsPage;
use super::rows::{row, value};
use crate::destination::PageEvent;
use crate::language::Language;
use crate::settings::Settings;
use crate::sheet::Entry;

const NAME: &str = "YouTube's language";
const PHONES: &str = "Phone's language";
const NOTE: &str =
    "For what YouTube sends, like titles, dates and comments. Most of FerrisTube's own text stays in English.";

impl SettingsPage {
    pub(super) fn render_language(&self, theme: &Theme, cx: &Context<Self>) -> Stateful<Div> {
        let settings = cx.global::<Settings>();
        let chosen = settings.language.as_ref().map(|code| settings.language_name.as_ref().unwrap_or(code).clone());
        let shown = match &self.languages {
            Some(_) => "Loading...".to_owned(),
            None => chosen.unwrap_or_else(|| PHONES.to_owned()),
        };
        row("language", NAME.into(), None, theme)
            .child(value(shown, theme))
            .on_click(cx.listener(|this, _, _, cx| this.ask_for_languages(cx)))
    }

    fn ask_for_languages(&mut self, cx: &mut Context<Self>) {
        if self.languages.is_some() {
            return;
        }
        let backend = cx.global::<Backend>();
        let youtube = backend.youtube.clone();
        let menu = backend.run(async move { youtube.locale_menu().await });
        self.languages = Some(cx.spawn(async move |this, cx| {
            let menu = menu.await;
            let _ = this.update(cx, |this, cx| {
                this.languages = None;
                match menu {
                    Ok(menu) => Self::offer_languages(menu.languages, cx),
                    Err(error) => {
                        log::log!(unless_offline(&error, Level::Warn), "the languages didn't load: {error:#}");
                        cx.emit(PageEvent::Say("The languages didn't load. Try again.".into()));
                    }
                }
                cx.notify();
            });
        }));
        cx.notify();
    }

    fn offer_languages(languages: Vec<LocaleChoice>, cx: &mut Context<Self>) {
        let chosen = cx.global::<Settings>().language.clone();
        let phones = |_: &mut Window, cx: &mut App| Language::choose(None, cx);
        let entries = languages.into_iter().map(|language| {
            let (name, is_chosen) = (language.name.clone(), chosen.as_ref() == Some(&language.code));
            Entry::choice(name, is_chosen, Rc::new(move |_, cx| Language::choose(Some(&language), cx)))
        });
        let phones = Entry::choice(PHONES, chosen.is_none(), Rc::new(phones));
        let entries = [phones].into_iter().chain(entries).collect();
        Self::offer_with(NAME, Some(NOTE), entries, cx);
    }
}

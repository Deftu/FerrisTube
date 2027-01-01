use ferristube_backend::Backend;
use ferristube_innertube::{Locale, LocaleChoice, closest_language};
use ferristube_phone_sys::languages;
use gpui::{App, Global};

use crate::settings::Settings;

// What YouTube is asked to answer in. Without one, it decides. Whoever shows something of it observes this.
#[derive(Clone, PartialEq, Eq)]
pub struct Language(pub Option<String>);

impl Global for Language {}

impl Language {
    // To call when the settings or the phone's may have changed.
    pub fn follow(cx: &mut App) {
        let chosen = cx.global::<Settings>().language.clone();
        let wanted = Self(chosen.or_else(|| closest_language(languages()).map(str::to_owned)));
        if cx.try_global::<Self>() == Some(&wanted) {
            return;
        }
        let locale = Locale { language: wanted.0.clone(), ..Locale::default() };
        cx.global::<Backend>().youtube.set_locale(locale);
        cx.set_global(wanted);
    }

    // Nothing stands for the phone's own.
    pub fn choose(choice: Option<&LocaleChoice>, cx: &mut App) {
        let (code, name) = choice.map(|choice| (choice.code.clone(), choice.name.clone())).unzip();
        Settings::change(|settings| (settings.language, settings.language_name) = (code, name), cx);
        Self::follow(cx);
    }
}

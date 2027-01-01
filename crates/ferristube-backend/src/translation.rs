use anyhow::Result;
use ferristube_innertube::{RichText, TranslateOffer};
use gpui::{App, SharedString};

use crate::words::{Word, word};

const ORIGINAL: &str = "See original (Translated by Google)";

// What someone wrote in another language, and what YouTube makes of it.
pub struct Translation {
    offer: TranslateOffer,
    text: Option<RichText>,
    is_shown: bool,
    is_loading: bool,
}

impl From<TranslateOffer> for Translation {
    fn from(offer: TranslateOffer) -> Self {
        Self { offer, text: None, is_shown: false, is_loading: false }
    }
}

impl Translation {
    // What the button does next.
    pub fn label(&self, cx: &App) -> SharedString {
        if self.is_loading {
            word(Word::Translating, cx)
        } else if self.shown().is_some() {
            self.offer.original.clone().map_or(ORIGINAL.into(), Into::into)
        } else {
            self.offer.label.clone().into()
        }
    }

    pub fn shown(&self) -> Option<&RichText> {
        self.text.as_ref().filter(|_| self.is_shown)
    }

    pub fn is_waiting(&self) -> bool {
        self.is_loading
    }

    // Returns what to ask YouTube for, if it wasn't asked before.
    pub fn toggle(&mut self) -> Option<TranslateOffer> {
        if self.is_loading {
            return None;
        }
        self.is_shown = !self.is_shown;
        self.is_loading = self.is_shown && self.text.is_none();
        self.is_loading.then(|| self.offer.clone())
    }

    // Whether there is one now.
    pub fn receive(&mut self, text: Result<RichText>) -> bool {
        self.is_loading = false;
        match text {
            Ok(text) => self.text = Some(text),
            Err(error) => {
                log::warn!("a translation didn't load: {error:#}");
                self.is_shown = false;
            }
        }
        self.is_shown
    }
}

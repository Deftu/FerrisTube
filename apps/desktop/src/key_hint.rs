use gpui::{AnyView, App, SharedString, Window};

use crate::keymap::Keymap;
use crate::shortcuts::Shortcut;
use crate::tooltip::tooltip;

// The label of a button, with the key that does the same.
#[derive(Clone)]
pub struct KeyHint {
    label: SharedString,
    shortcut: Option<Shortcut>,
}

impl From<&'static str> for KeyHint {
    fn from(label: &'static str) -> Self {
        SharedString::from(label).into()
    }
}

impl From<SharedString> for KeyHint {
    fn from(label: SharedString) -> Self {
        Self { label, shortcut: None }
    }
}

impl<L: Into<SharedString>> From<(L, Shortcut)> for KeyHint {
    fn from((label, shortcut): (L, Shortcut)) -> Self {
        Self { label: label.into(), shortcut: Some(shortcut) }
    }
}

impl KeyHint {
    // It's only written once the tooltip shows.
    pub fn tooltip(self) -> impl Fn(&mut Window, &mut App) -> AnyView + 'static {
        move |window, cx| tooltip(self.text())(window, cx)
    }

    fn text(&self) -> SharedString {
        let keymap = Keymap::active();
        match self.shortcut.and_then(|shortcut| keymap.keys(shortcut).first()) {
            Some(press) => format!("{} ({})", self.label, press.hint()).into(),
            None => self.label.clone(),
        }
    }
}

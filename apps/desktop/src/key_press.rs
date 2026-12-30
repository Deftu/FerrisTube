use std::borrow::Cow;

use ferristube_gpui_sys::SYSTEM;
use gpui::Keystroke;

// On the number pad.
pub const ADD: &str = "add";
pub const SUBTRACT: &str = "subtract";
// Stands for all ten number keys.
pub const DIGITS: &str = "0..9";

const TAKEN: &str =
    SYSTEM.words("Windows uses that key. Press another one.", "Your system uses that key. Press another one.");
// Of Command, Option and Shift.
const MAC_NAMES: [&str; 3] = ["⌘", "⌥", "⇧"];

const NAMED: [(&str, &str); 17] = [
    ("escape", "ESCAPE"),
    ("space", "SPACE"),
    ("left", "←"),
    ("right", "→"),
    ("up", "↑"),
    ("down", "↓"),
    ("home", "HOME"),
    ("end", "END"),
    ("pageup", "PAGE UP"),
    ("pagedown", "PAGE DOWN"),
    ("insert", "INSERT"),
    ("delete", "DELETE"),
    ("backspace", "BACKSPACE"),
    (ADD, "NUMPAD +"),
    (SUBTRACT, "NUMPAD -"),
    ("back", "BROWSER BACK"),
    ("forward", "BROWSER FORWARD"),
];

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Held {
    pub control: bool,
    pub alt: bool,
    pub shift: bool,
}

impl Held {
    pub const NOTHING: Self = Self { control: false, alt: false, shift: false };
    pub const SHIFT: Self = Self { shift: true, ..Self::NOTHING };
    pub const CONTROL: Self = Self { control: true, ..Self::NOTHING };
    pub const ALT: Self = Self { alt: true, ..Self::NOTHING };
}

// A key with what is held down at the same time.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KeyPress {
    pub held: Held,
    pub key: Cow<'static, str>,
}

impl KeyPress {
    pub fn new(held: Held, key: &'static str) -> Self {
        Self { held, key: Cow::Borrowed(key) }
    }

    // From the settings file, like "ctrl+shift+left".
    pub fn parse(text: &str) -> Option<Self> {
        let (mut held, mut key) = (Held::NOTHING, text);
        while let Some((name, rest)) = key.split_once('+').filter(|(name, rest)| !name.is_empty() && !rest.is_empty()) {
            match name {
                "ctrl" => held.control = true,
                "alt" => held.alt = true,
                "shift" => held.shift = true,
                _ => return None,
            }
            key = rest;
        }
        Self::known(held, key)
    }

    // The reason why not is for the person.
    pub fn from_keystroke(keystroke: &Keystroke) -> Result<Self, &'static str> {
        let (held, key) = parts(keystroke).ok_or(TAKEN)?;
        let press = Self::known(held, key).ok_or("That key can't be used. Press another one.")?;
        press.fixed_use().map_or(Ok(press), Err)
    }

    fn known(held: Held, key: &str) -> Option<Self> {
        let (held, key) = shifted(held, key);
        let mut letters = key.chars();
        let is_letter = letters.next().is_some_and(|letter| !letter.is_control() && !letter.is_whitespace());
        let is_known = (is_letter && letters.next().is_none())
            || key == DIGITS
            || NAMED.iter().any(|(name, _)| *name == key)
            || is_function_key(key)
            || matches!(key, "enter" | "escape" | "tab" | "menu");
        is_known.then(|| Self { held, key: Cow::Owned(key.to_lowercase()) })
    }

    // Why nothing else can have the key.
    pub fn fixed_use(&self) -> Option<&'static str> {
        let Held { control, alt, shift } = self.held;
        match self.key.as_ref() {
            "enter" => Some("Enter always presses what is selected. Press another key."),
            "escape" => Some("Escape always closes things. Press another key."),
            "tab" => Some("Tab always moves the selection. Press another key."),
            "menu" => Some("That key always opens a menu. Press another one."),
            "f10" if shift => Some("Shift+F10 always opens a menu. Press another key."),
            "f4" | "space" if alt => Some(TAKEN),
            "a" | "c" if control && !alt && !shift => Some(if SYSTEM.has_command_key {
                "⌘A and ⌘C always select and copy text. Press another key."
            } else {
                "Ctrl+A and Ctrl+C always select and copy text. Press another key."
            }),
            _ => None,
        }
    }

    pub fn is_digit(&self) -> bool {
        is_digit(&self.key)
    }

    pub fn saved(&self) -> String {
        self.with_held(["ctrl", "alt", "shift"], &self.key)
    }

    pub fn name(&self) -> String {
        self.with_held(if SYSTEM.has_command_key { MAC_NAMES } else { ["CONTROL", "ALT", "SHIFT"] }, &self.key_name())
    }

    // The short way, for a tooltip.
    pub fn hint(&self) -> String {
        if self.held == Held::NOTHING && self.key.chars().count() == 1 {
            return self.key.to_string();
        }
        let name = self.key_name().to_lowercase();
        let mut letters = name.chars();
        let name: String = letters.next().into_iter().flat_map(char::to_uppercase).chain(letters).collect();
        self.with_held(if SYSTEM.has_command_key { MAC_NAMES } else { ["Ctrl", "Alt", "Shift"] }, &name)
    }

    fn key_name(&self) -> Cow<'_, str> {
        if is_function_key(&self.key) {
            return self.key.to_uppercase().into();
        }
        NAMED.iter().find(|(key, _)| *key == self.key).map_or(self.key.as_ref(), |(_, name)| name).into()
    }

    fn with_held(&self, names: [&str; 3], key: &str) -> String {
        let mut text = String::new();
        let Held { control, alt, shift } = self.held;
        for (name, _) in names.into_iter().zip([control, alt, shift]).filter(|(_, is_held)| *is_held) {
            text.push_str(name);
            text.push('+');
        }
        text + key
    }
}

// Nothing when a key is held that belongs to the system: the Windows key, or Control on a Mac. Command does there what
// Control does elsewhere.
pub fn parts(keystroke: &Keystroke) -> Option<(Held, &str)> {
    let modifiers = keystroke.modifiers;
    let (control, other) = if SYSTEM.has_command_key {
        (modifiers.platform, modifiers.control)
    } else {
        (modifiers.control, modifiers.platform)
    };
    let held = Held { control, alt: modifiers.alt, shift: modifiers.shift };
    (!other).then(|| shifted(held, &keystroke.key))
}

// Not every keyboard says which character Shift makes.
fn shifted(held: Held, key: &str) -> (Held, &str) {
    let key = match key {
        "," if held.shift => "<",
        "." if held.shift => ">",
        "/" if held.shift => "?",
        key => return (held, key),
    };
    (Held { shift: false, ..held }, key)
}

pub fn is_digit(key: &str) -> bool {
    key.len() == 1 && key.as_bytes()[0].is_ascii_digit()
}

fn is_function_key(key: &str) -> bool {
    key.strip_prefix('f').and_then(|number| number.parse::<u8>().ok()).is_some_and(|number| (1..=24).contains(&number))
}

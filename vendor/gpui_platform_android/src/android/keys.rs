use gpui::{Keystroke, Modifiers};

// android.view.KeyEvent
const META_SHIFT_ON: i32 = 0x1;
const META_ALT_ON: i32 = 0x2;
const META_CTRL_ON: i32 = 0x1000;
const META_META_ON: i32 = 0x10000;

/// The keystroke for a key of a keyboard, or nothing for keys that belong to the system.
/// `character` is what it types, `plain_character` what it would type without modifiers.
pub(crate) fn keystroke(key_code: i32, meta_state: i32, character: i32, plain_character: i32) -> Option<Keystroke> {
    let has = |flag| meta_state & flag != 0;
    let modifiers = Modifiers {
        control: has(META_CTRL_ON),
        alt: has(META_ALT_ON),
        shift: has(META_SHIFT_ON),
        platform: has(META_META_ON),
        function: false,
    };
    if let Some(key) = named(key_code) {
        return Some(Keystroke { modifiers, key: key.into(), key_char: (key == "space").then(|| " ".into()) });
    }
    let typed = printable(character);
    let key = printable(plain_character).or(typed)?;
    Some(Keystroke { modifiers, key: key.to_lowercase().collect(), key_char: typed.map(String::from) })
}

/// Whether the key only deletes. A keyboard sends those too, over and over while its backspace is held.
pub(crate) fn is_deleting(key_code: i32) -> bool {
    matches!(key_code, 67 | 112)
}

// Dead keys have the highest bit set, and are left to the software keyboard.
fn printable(character: i32) -> Option<char> {
    u32::try_from(character).ok().and_then(char::from_u32).filter(|character| !character.is_control())
}

fn named(key_code: i32) -> Option<&'static str> {
    Some(match key_code {
        19 => "up",
        20 => "down",
        21 => "left",
        22 => "right",
        61 => "tab",
        62 => "space",
        23 | 66 | 160 => "enter",
        67 => "backspace",
        92 => "pageup",
        93 => "pagedown",
        111 => "escape",
        112 => "delete",
        122 => "home",
        123 => "end",
        124 => "insert",
        131 => "f1",
        132 => "f2",
        133 => "f3",
        134 => "f4",
        135 => "f5",
        136 => "f6",
        137 => "f7",
        138 => "f8",
        139 => "f9",
        140 => "f10",
        141 => "f11",
        142 => "f12",
        _ => return None,
    })
}

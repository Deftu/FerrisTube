use gpui::{Autocapitalize, TextInputAction, TextInputConfiguration};

// android.text.InputType
const TYPE_CLASS_TEXT: i32 = 0x1;
const TYPE_TEXT_FLAG_CAP_CHARACTERS: i32 = 0x1000;
const TYPE_TEXT_FLAG_CAP_WORDS: i32 = 0x2000;
const TYPE_TEXT_FLAG_CAP_SENTENCES: i32 = 0x4000;
const TYPE_TEXT_FLAG_AUTO_CORRECT: i32 = 0x8000;
const TYPE_TEXT_FLAG_NO_SUGGESTIONS: i32 = 0x80000;

// android.view.inputmethod.EditorInfo
const IME_ACTION_UNSPECIFIED: i32 = 0;
const IME_ACTION_GO: i32 = 2;
const IME_ACTION_SEARCH: i32 = 3;
const IME_ACTION_SEND: i32 = 4;
const IME_ACTION_NEXT: i32 = 5;
const IME_ACTION_DONE: i32 = 6;
const IME_ACTION_PREVIOUS: i32 = 7;
const IME_FLAG_NO_PERSONALIZED_LEARNING: i32 = 0x0100_0000;
const IME_FLAG_NO_FULLSCREEN: i32 = 0x0200_0000;
const IME_FLAG_NO_EXTRACT_UI: i32 = 0x1000_0000;
const IME_FLAG_NO_ENTER_ACTION: i32 = 0x4000_0000;

/// What a keyboard is told about a field: its input type and its IME options.
pub(crate) fn for_keyboard(configuration: &TextInputConfiguration) -> [i32; 2] {
    let mut input_type = TYPE_CLASS_TEXT;
    input_type |= match configuration.autocapitalize {
        Autocapitalize::None => 0,
        Autocapitalize::Words => TYPE_TEXT_FLAG_CAP_WORDS,
        Autocapitalize::Sentences => TYPE_TEXT_FLAG_CAP_SENTENCES,
        Autocapitalize::Characters => TYPE_TEXT_FLAG_CAP_CHARACTERS,
    };
    if configuration.autocorrect {
        input_type |= TYPE_TEXT_FLAG_AUTO_CORRECT;
    }

    // A keyboard would cover a phone on its side with a field of its own.
    let mut options = IME_FLAG_NO_FULLSCREEN | IME_FLAG_NO_EXTRACT_UI;
    options |= match configuration.input_action {
        TextInputAction::Unspecified => IME_ACTION_UNSPECIFIED,
        TextInputAction::Enter => IME_FLAG_NO_ENTER_ACTION,
        TextInputAction::Done => IME_ACTION_DONE,
        TextInputAction::Go => IME_ACTION_GO,
        TextInputAction::Next => IME_ACTION_NEXT,
        TextInputAction::Previous => IME_ACTION_PREVIOUS,
        TextInputAction::Search => IME_ACTION_SEARCH,
        TextInputAction::Send => IME_ACTION_SEND,
    };
    if !configuration.suggestions {
        input_type |= TYPE_TEXT_FLAG_NO_SUGGESTIONS;
        options |= IME_FLAG_NO_PERSONALIZED_LEARNING;
    }
    [input_type, options]
}

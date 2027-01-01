use serde_json::Value;

use super::Word;
use super::lists::{menu_entry, name};
use crate::json::{array, find, text};

const BUTTONS: [&str; 4] = ["playerOverlay", "reelPlayerOverlayViewModel", "actionBar", "reelActionBarViewModel"];

fn overlay(response: &Value) -> &Value {
    &response["overlay"]["reelPlayerOverlayRenderer"]
}

fn buttons(overlay: &Value) -> &[Value] {
    array(&BUTTONS.iter().fold(overlay, |value, key| &value[*key])["buttonViewModels"])
}

pub(super) fn words(response: &Value) -> Vec<(Word, String)> {
    let overlay = overlay(response);
    if overlay.is_null() {
        return Vec::new();
    }
    let mut words = Vec::new();
    for button in buttons(overlay) {
        if button["buttonViewModel"]["iconName"].as_str().is_some_and(|icon| icon.starts_with("REMIX")) {
            words.push((Word::Remix, text(&button["buttonViewModel"]["title"])));
        }
    }
    for (icon, word) in [
        ("ALIGN_LEFT", Word::AboutShort),
        ("CLOSED_CAPTION", Word::Captions),
        ("SPEEDOMETER", Word::Speed),
        ("PERSON_RADAR", Word::AudioTrack),
        ("PLAYER_FULL_ENTER_ALT", Word::FullScreen),
        ("FEEDBACK", Word::Feedback),
    ] {
        words.push((word, menu_entry(&overlay["menu"], icon).and_then(name)));
    }
    words.into_iter().filter_map(|(word, text)| Some((word, text?))).collect()
}

// What other pages say too, for someone who begins with Shorts.
pub(super) fn spare_words(response: &Value) -> Vec<(Word, String)> {
    let overlay = overlay(response);
    if overlay.is_null() {
        return Vec::new();
    }
    let menu = &overlay["menu"];
    let entry = |icon| menu_entry(menu, icon);
    let button = |icon: &str| {
        buttons(overlay).iter().map(|button| &button["buttonViewModel"]).find(|button| button["iconName"] == icon)
    };
    // The title is the number of likes, if there are any.
    let like = find(&overlay["playerOverlay"], "likeButtonViewModel")
        .and_then(|like| find(like, "defaultButtonViewModel"))
        .map(|like| &like["buttonViewModel"])
        .and_then(|like| {
            text(&like["title"]).filter(|title| !title.contains(char::is_numeric)).or_else(|| text(&like["tooltip"]))
        });
    let subscribe = find(&overlay["playerOverlay"], "subscribeButtonViewModel");
    let words = [
        (Word::Like, like),
        (Word::CaptionsOff, entry("CLOSED_CAPTION").and_then(|entry| text(&entry["selectionText"]))),
        (Word::SaveToPlaylist, entry("BOOKMARK_BORDER").and_then(name)),
        (Word::Report, entry("FLAG").and_then(name)),
        (Word::MoreActions, text(&menu["menuRenderer"]["accessibility"]["accessibilityData"]["label"])),
        (Word::Share, button("SHORTS_SHARE").and_then(|button| text(&button["title"]))),
        (Word::Comments, button("SHORTS_COMMENT").and_then(|button| text(&button["tooltip"]))),
        (Word::Subscribe, subscribe.and_then(|button| text(&button["buttonViewModel"]["title"]))),
    ];
    words.into_iter().filter_map(|(word, text)| Some((word, text?))).collect()
}

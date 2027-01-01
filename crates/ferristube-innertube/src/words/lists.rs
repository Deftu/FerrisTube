use serde_json::Value;

use super::Word;
use crate::cards::links_to_playlist;
use crate::json::{array, find, find_all, text};

// Of the header of a playlist, a channel or a search.
pub(super) fn words(response: &Value) -> Vec<(Word, String)> {
    let header = &response["header"]["pageHeaderRenderer"]["content"]["pageHeaderViewModel"];
    let mut words = Vec::new();
    if header.is_object() {
        words.extend(buttons(&header["actions"]["flexibleActionsViewModel"]["actionsRows"]));
        let more = text(&header["description"]["descriptionPreviewViewModel"]["truncationText"]);
        words.push((Word::MoreInList, more.map(|more| more.trim_matches(['.', '…', ' ', '\u{a0}']).to_owned())));
    }
    for tab in array(&response["contents"]["twoColumnBrowseResultsRenderer"]["tabs"]) {
        let tab = &tab["tabRenderer"];
        let url = tab["endpoint"]["commandMetadata"]["webCommandMetadata"]["url"].as_str();
        if url.is_some_and(|url| url.ends_with("/playlists")) {
            words.push((Word::Playlists, text(&tab["title"])));
        }
    }
    let search = &response["header"]["searchHeaderRenderer"]["searchFilterButton"];
    if search.is_object() {
        let window = find(search, "searchFilterOptionsDialogRenderer");
        words.extend([
            (Word::Filters, text(&search["buttonRenderer"]["text"])),
            (Word::SearchFilters, window.and_then(|window| text(&window["title"]))),
        ]);
    }
    words.into_iter().filter_map(|(word, text)| Some((word, text?))).collect()
}

fn buttons(rows: &Value) -> Vec<(Word, Option<String>)> {
    let mut words = Vec::new();
    for action in array(rows).iter().flat_map(|row| array(&row["actions"])) {
        let button = &action["buttonViewModel"];
        match button["iconName"].as_str() {
            Some("PLAY_ARROW") => words.push((Word::PlayAll, text(&button["title"]))),
            Some("MORE_VERT") => words.push((Word::Shuffle, menu_entry(button, "SHUFFLE").and_then(name))),
            _ => {}
        }
        let save = &action["toggleButtonViewModel"];
        let (off, on) =
            (&save["defaultButtonViewModel"]["buttonViewModel"], &save["toggledButtonViewModel"]["buttonViewModel"]);
        if off["iconName"] == "PLAYLIST_ADD" {
            let question = find(&off["onTap"], "modalWithTitleAndButtonRenderer");
            words.extend([
                (Word::SavePlaylist, text(&off["tooltip"])),
                (Word::DropPlaylist, text(&on["tooltip"])),
                (Word::SignInToSavePlaylist, question.and_then(|question| text(&question["content"]))),
            ]);
        }
    }
    words
}

// What can be anywhere in an answer, and what another page says too. It's only looked for while it's missing.
pub(super) fn spare_words(response: &Value, lacks: impl Fn(Word) -> bool) -> Vec<(Word, String)> {
    let mut words = Vec::new();
    if lacks(Word::AddToQueue) {
        let entry = menu_entry(response, "ADD_TO_QUEUE_TAIL");
        words.push((Word::AddToQueue, entry.and_then(name)));
        words.push((Word::AddedToQueue, entry.and_then(|entry| text(find(entry, "responseText")?))));
    }
    if lacks(Word::SaveToPlaylist) {
        words.push((Word::SaveToPlaylist, menu_entry(response, "BOOKMARK_BORDER").and_then(name)));
        words.push((Word::Share, menu_entry(response, "SHARE").and_then(name)));
    }
    if lacks(Word::MoreActions) {
        let button = find(response, "lockupMetadataViewModel").map(|card| &card["menuButton"]["buttonViewModel"]);
        words.push((Word::MoreActions, button.and_then(|button| text(&button["accessibilityText"]))));
    }
    if lacks(Word::WatchLater) {
        words.extend(watch_later(response));
    }
    if lacks(Word::FullPlaylist) || lacks(Word::FullPodcast) {
        words.extend(playlist_links(response));
    }
    if lacks(Word::MoreInfo)
        && let Some(about) = find(&response["onResponseReceivedEndpoints"], "aboutChannelRenderer")
    {
        let details = &about["metadata"]["aboutChannelViewModel"];
        words.extend([
            (Word::Description, text(&details["descriptionLabel"])),
            (Word::Biography, text(&details["artistBioLabel"])),
            (Word::Links, text(&details["customLinksLabel"])),
            (Word::MoreInfo, text(&details["additionalInfoLabel"])),
            (Word::ShareChannel, text(&about["shareChannel"]["buttonRenderer"]["text"])),
        ]);
    }
    let contents = &response["contents"]["twoColumnBrowseResultsRenderer"];
    if contents.is_object() {
        if lacks(Word::TrailerMore) {
            let trailer = find(contents, "channelVideoPlayerRenderer");
            words.push((Word::TrailerMore, trailer.and_then(|trailer| text(&trailer["readMoreText"]))));
        }
        if lacks(Word::SortBy) {
            let menu = find(contents, "channelSubMenuRenderer");
            let menu = menu.map(|menu| &menu["sortSetting"]["sortFilterSubMenuRenderer"]["title"]);
            words.push((Word::SortBy, menu.and_then(text)));
        }
    }
    if lacks(Word::Subscribe) {
        words.extend(subscribe(&response["header"]["pageHeaderRenderer"]));
    }
    words.into_iter().filter_map(|(word, text)| Some((word, text?))).collect()
}

// Of a new menu or an old one.
pub(super) fn menu_entry<'a>(menu: &'a Value, icon: &str) -> Option<&'a Value> {
    let mut entries = Vec::new();
    find_all(menu, "listItemViewModel", &mut entries);
    find_all(menu, "menuServiceItemRenderer", &mut entries);
    entries.into_iter().find(|entry| {
        entry["icon"]["iconType"] == icon || find(&entry["leadingImage"], "imageName").is_some_and(|name| name == icon)
    })
}

pub(super) fn name(entry: &Value) -> Option<String> {
    text(&entry["title"]).or_else(|| text(&entry["text"]))
}

// The buttons on a picture.
fn watch_later(response: &Value) -> Vec<(Word, Option<String>)> {
    let mut groups = Vec::new();
    find_all(response, "thumbnailHoverOverlayToggleActionsViewModel", &mut groups);
    for button in groups.into_iter().flat_map(|group| array(&group["buttons"])) {
        let side = |side: &str| &button["toggleButtonViewModel"][side]["buttonViewModel"];
        let (off, on) = (side("defaultButtonViewModel"), side("toggledButtonViewModel"));
        if off["iconName"] == "WATCH_LATER" {
            return vec![
                (Word::WatchLater, text(&off["accessibilityText"])),
                (Word::Added, text(&on["accessibilityText"])),
            ];
        }
    }
    let mut buttons = Vec::new();
    find_all(response, "thumbnailOverlayToggleButtonRenderer", &mut buttons);
    let button = buttons.into_iter().find(|button| button["untoggledIcon"]["iconType"] == "WATCH_LATER");
    button.map_or_else(Vec::new, |button| {
        vec![(Word::WatchLater, text(&button["untoggledTooltip"])), (Word::Added, text(&button["toggledTooltip"]))]
    })
}

// The last line of their cards.
fn playlist_links(response: &Value) -> Vec<(Word, Option<String>)> {
    let mut cards = Vec::new();
    find_all(response, "lockupViewModel", &mut cards);
    let link = |kind: &str| {
        let mut cards = cards.iter().filter(|card| card["contentType"] == kind);
        cards.find_map(|card| {
            let rows = find(&card["metadata"], "metadataRows")?;
            let mut parts = array(rows).iter().flat_map(|row| array(&row["metadataParts"]));
            text(&parts.find(|part| links_to_playlist(part))?["text"])
        })
    };
    vec![
        (Word::FullPlaylist, link("LOCKUP_CONTENT_TYPE_PLAYLIST")),
        (Word::FullPodcast, link("LOCKUP_CONTENT_TYPE_PODCAST")),
    ]
}

fn subscribe(header: &Value) -> Vec<(Word, Option<String>)> {
    if let Some(button) = find(header, "subscribeButtonViewModel") {
        return vec![
            (Word::Subscribe, text(&button["subscribeButtonContent"]["buttonText"])),
            (Word::Subscribed, text(&button["unsubscribeButtonContent"]["buttonText"])),
        ];
    }
    // For a guest it's an ordinary button that asks to sign in, and the only one without an icon.
    let rows = find(header, "actionsRows").map_or(&[][..], array);
    let mut buttons = rows.iter().flat_map(|row| array(&row["actions"])).map(|action| &action["buttonViewModel"]);
    let button = buttons.find(|button| {
        button["iconName"].is_null() && find(&button["onTap"], "modalWithTitleAndButtonRenderer").is_some()
    });
    vec![(Word::Subscribe, button.and_then(|button| text(&button["title"])))]
}

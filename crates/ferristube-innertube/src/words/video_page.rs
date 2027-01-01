use serde_json::Value;

use super::Word;
use crate::json::{array, find, text};

// Of the page below a video, and of the playlist beside it.
pub(super) fn words(response: &Value) -> Vec<(Word, String)> {
    let page = &response["contents"]["twoColumnWatchNextResults"];
    if page.is_null() {
        return Vec::new();
    }
    let null = &Value::Null;
    let primary = find(&page["results"], "videoPrimaryInfoRenderer").unwrap_or(null);
    let secondary = find(&page["results"], "videoSecondaryInfoRenderer").unwrap_or(null);
    let mut words = owner(secondary);
    words.extend(buttons(&primary["videoActions"]["menuRenderer"]));
    words.extend(panels(&response["engagementPanels"]));
    words.extend(playlist(&page["playlist"]["playlist"]));
    let overlay = &response["playerOverlays"]["playerOverlayRenderer"];
    let autoplay = find(overlay, "autoplaySwitchButtonRenderer").unwrap_or(null);
    let peak = find(&response["frameworkUpdates"], "timedMarkerDecorations").unwrap_or(null);
    let note = find(&page["results"], "infoPanelContainerRenderer")
        .and_then(|note| find(&note["menu"], "menuNavigationItemRenderer"));
    words.extend([
        (Word::AutoplayIsOn, label(&autoplay["enabledAccessibilityData"])),
        (Word::AutoplayIsOff, label(&autoplay["disabledAccessibilityData"])),
        (Word::UpNext, text(&overlay["autoplay"]["playerOverlayAutoplayRenderer"]["title"])),
        (Word::MostReplayed, text(&peak[0]["label"])),
        (Word::WhyThis, note.and_then(|note| text(&note["text"]))),
    ]);
    words.into_iter().filter_map(|(word, text)| Some((word, text?))).collect()
}

fn label(data: &Value) -> Option<String> {
    text(&data["accessibilityData"]["label"])
}

fn owner(secondary: &Value) -> Vec<(Word, Option<String>)> {
    let subscribe = &secondary["subscribeButton"]["subscribeButtonRenderer"];
    let collaborators = find(&secondary["owner"]["videoOwnerRenderer"]["navigationEndpoint"], "dialogHeaderViewModel");
    let more = text(&secondary["showMoreText"]);
    vec![
        (Word::More, more.map(|more| more.trim_matches(['.', '…', ' ', '\u{a0}']).to_owned())),
        (Word::Less, text(&secondary["showLessText"])),
        (Word::Subscribe, text(&subscribe["unsubscribedButtonText"])),
        (Word::Subscribed, text(&subscribe["subscribedButtonText"])),
        (Word::Unsubscribe, text(&subscribe["unsubscribeButtonText"])),
        (Word::SignInToSubscribe, sign_in(&subscribe["signInEndpoint"])),
        (Word::Collaborators, collaborators.and_then(|window| text(&window["headline"]))),
    ]
}

// What YouTube says to someone who needs an account for it.
fn sign_in(command: &Value) -> Option<String> {
    text(&find(command, "modalWithTitleAndButtonRenderer")?["content"])
}

fn buttons(menu: &Value) -> Vec<(Word, Option<String>)> {
    let mut words = vec![(Word::MoreActions, label(&menu["accessibility"]))];
    for button in array(&menu["topLevelButtons"]) {
        let side = |model: &str, side: &str| {
            let button = find(find(button, model)?, side)?;
            Some(&button["buttonViewModel"])
        };
        let liked = |of| text(&side("likeButtonViewModel", of)?["tooltip"]);
        let dislike = side("dislikeButtonViewModel", "defaultButtonViewModel");
        words.extend([
            (Word::Like, liked("defaultButtonViewModel")),
            (Word::Unlike, liked("toggledButtonViewModel")),
            (Word::Dislike, dislike.and_then(|button| text(&button["title"]))),
        ]);
        let button = &button["buttonViewModel"];
        if button["iconName"] == "SHARE" {
            words.push((Word::Share, text(&button["title"])));
        }
    }
    for item in array(&menu["flexibleItems"]) {
        let button = &item["menuFlexibleItemRenderer"]["topLevelButton"]["buttonViewModel"];
        if button["iconName"] == "PLAYLIST_ADD" {
            words.extend([
                (Word::Save, text(&button["title"])),
                (Word::SaveToPlaylist, text(&button["accessibilityText"])),
                (Word::SignInToSave, sign_in(&button["onTap"])),
            ]);
        }
    }
    let report = array(&menu["items"]).iter().map(|item| &item["menuServiceItemRenderer"]);
    let report = report.filter(|item| item["icon"]["iconType"] == "FLAG").find_map(|item| text(&item["text"]));
    words.push((Word::Report, report));
    words
}

fn panels(panels: &Value) -> Vec<(Word, Option<String>)> {
    let mut words = Vec::new();
    for panel in array(panels).iter().map(|panel| &panel["engagementPanelSectionListRenderer"]) {
        let id = panel["panelIdentifier"].as_str().or_else(|| panel["targetId"].as_str()).unwrap_or_default();
        let title = || text(&panel["header"]["engagementPanelTitleHeaderRenderer"]["title"]);
        match id {
            "engagement-panel-comments-section" => words.push((Word::Comments, title())),
            "engagement-panel-searchable-transcript" => words.push((Word::Transcript, title())),
            "engagement-panel-structured-description" => {
                words.push((Word::Description, title()));
                words.extend(description(&panel["content"]["structuredDescriptionContentRenderer"]));
            }
            _ if id.starts_with("engagement-panel-macro-markers") => {
                let repeat = find(&panel["content"], "repeatButton").map(|button| &button["toggleButtonRenderer"]);
                words.extend([
                    (Word::RepeatIsOn, repeat.and_then(|button| label(&button["toggledAccessibilityData"]))),
                    (Word::RepeatIsOff, repeat.and_then(|button| label(&button["accessibilityData"]))),
                ]);
            }
            _ => {}
        }
    }
    words
}

fn description(content: &Value) -> Vec<(Word, Option<String>)> {
    let mut words = Vec::new();
    for item in array(&content["items"]) {
        let facts = &item["videoDescriptionHeaderRenderer"]["factoid"];
        // Without likes, the first one is another fact. The views are in a box of their own.
        if array(facts).iter().filter(|fact| fact["factoidRenderer"].is_object()).count() > 1 {
            words.push((Word::Likes, text(&facts[0]["factoidRenderer"]["label"])));
        }
        let cards = &item["horizontalCardListRenderer"];
        if find(&cards["cards"], "macroMarkersListItemRenderer").is_some() {
            let header = &cards["header"]["richListHeaderRenderer"];
            words.extend([
                (Word::Chapters, text(&header["title"])),
                (Word::ViewAll, text(&header["navigationButton"]["buttonRenderer"]["text"])),
            ]);
        }
        let transcript = &item["videoDescriptionTranscriptSectionRenderer"];
        words.extend([
            (Word::TranscriptHint, text(&transcript["subHeaderText"])),
            (Word::ShowTranscript, text(&transcript["primaryButton"]["buttonRenderer"]["text"])),
        ]);
    }
    words
}

fn playlist(panel: &Value) -> Vec<(Word, Option<String>)> {
    let mut words = vec![(Word::Next, text(&panel["nextVideoLabel"]))];
    let loops = find(&panel["playlistButtons"], "playlistLoopButtonRenderer").unwrap_or(&Value::Null);
    for button in array(&loops["states"]).iter().filter_map(|state| find(state, "buttonRenderer")) {
        let word = match button["icon"]["iconType"].as_str() {
            Some("LOOP") => Word::LoopPlaylist,
            Some("LOOP_ACTIVE") => Word::LoopVideo,
            Some("LOOP_ONE_ACTIVE") => Word::LoopOff,
            _ => continue,
        };
        words.push((word, text(&button["tooltip"])));
    }
    let shuffle = array(&panel["playlistButtons"]["menuRenderer"]["topLevelButtons"])
        .iter()
        .map(|button| &button["toggleButtonRenderer"])
        .find(|button| button["defaultIcon"]["iconType"] == "SHUFFLE");
    if let Some(shuffle) = shuffle {
        let says = |command: &str| text(find(&shuffle[command], "responseText")?);
        words.extend([
            (Word::ShufflePlaylist, text(&shuffle["defaultTooltip"])),
            (Word::ShuffleIsOn, says("defaultServiceEndpoint")),
            (Word::ShuffleIsOff, says("toggledServiceEndpoint")),
        ]);
    }
    let save = find(&panel["menu"], "toggleMenuServiceItemRenderer").unwrap_or(&Value::Null);
    if save["defaultIcon"]["iconType"] == "LIBRARY_ADD" {
        words.extend([
            (Word::SaveToLibrary, text(&save["defaultText"])),
            (Word::RemoveFromLibrary, text(&save["toggledText"])),
        ]);
    }
    words
}

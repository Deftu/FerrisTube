use serde_json::Value;

use super::Word;
use crate::json::{array, find, text};

pub(super) fn words(response: &Value) -> Vec<(Word, String)> {
    let entities = array(&response["frameworkUpdates"]["entityBatchUpdate"]["mutations"]);
    let first = |kind: &str| entities.iter().map(|entity| &entity["payload"][kind]).find(|entity| entity.is_object());
    let Some(shared) = first("commentSharedEntityPayload") else { return Vec::new() };
    let (strings, buttons) = (&shared["strings"], &shared["toolbarShared"]);
    let toolbar = first("commentEntityPayload").map_or(&Value::Null, |comment| &comment["toolbar"]);
    let mut words = vec![
        (Word::ReadMore, text(&strings["expandText"])),
        (Word::ReadLess, text(&strings["collapseText"])),
        (Word::Reply, text(&strings["replyButtonText"])),
        (Word::ViewReplies, text(&strings["viewAllRepliesButtonA11y"])),
        (Word::Translating, text(&strings["translatingText"])),
        (Word::LikeComment, text(&toolbar["likeInactiveTooltip"])),
        (Word::DislikeComment, text(&toolbar["dislikeInactiveTooltip"])),
        (Word::RemoveDislike, text(&buttons["undislikeButtonA11y"])),
    ];
    for endpoint in array(&response["onResponseReceivedEndpoints"]) {
        for command in ["reloadContinuationItemsCommand", "appendContinuationItemsAction"] {
            let items = array(&endpoint[command]["continuationItems"]);
            words.extend(items.iter().flat_map(|item| header(&item["commentsHeaderRenderer"])));
            // Below comments there is no button, only below replies.
            let more = items.last().map(|last| &last["continuationItemRenderer"]["button"]["buttonRenderer"]["text"]);
            words.push((Word::MoreReplies, more.and_then(text)));
        }
    }
    words.into_iter().filter_map(|(word, text)| Some((word, text?))).collect()
}

fn header(header: &Value) -> Vec<(Word, Option<String>)> {
    if header.is_null() {
        return Vec::new();
    }
    let null = &Value::Null;
    let field = find(&header["createRenderer"], "commentSimpleboxRenderer").unwrap_or(null);
    let question = find(&field["prepareAccountEndpoint"], "modalWithTitleAndButtonRenderer").unwrap_or(null);
    let picker = find(header, "emojiPickerRenderer").unwrap_or(null);
    vec![
        (Word::AddComment, text(&field["placeholderText"])),
        (Word::SortBy, text(&header["sortMenu"]["sortFilterSubMenuRenderer"]["title"])),
        (Word::JoinIn, text(&question["title"])),
        (Word::SignInToGoOn, text(&question["content"])),
        (Word::SearchEmoji, text(&picker["searchPlaceholderText"])),
        (Word::NoEmoji, text(&picker["searchNoResultsText"])),
    ]
}

use serde_json::Value;

use crate::flag::ReportOffer;
use crate::json::{array, find, find_all, text};
use crate::menu::{MenuItem, Question, menu_items};
use crate::playlist_edit::{PlaylistEdit, Privacy};

// These two belong to the account itself.
const PERMANENT: [&str; 2] = ["WL", "LL"];
const MIX: &str = "RD";
// The ones whose numbers are known, for when YouTube's answer has no menu for it.
const ORDERS: [(&str, u32); 3] = [("Manual", 0), ("Date added (newest)", 1), ("Date added (oldest)", 2)];

// What the person who is signed in may change about a playlist.
#[derive(Clone, Debug, Default)]
pub struct PlaylistRights {
    // The title, the description and who can see it.
    pub can_edit: bool,
    pub can_reorder: bool,
    pub can_remove: bool,
    // Asks this first.
    pub delete: Option<Question>,
    pub privacy: Option<Privacy>,
    // Whether it is in the library. Nothing if it can't be put there.
    pub is_saved: Option<bool>,
    // The whole text, which the page's header can cut short.
    pub description: String,
    pub orders: Vec<PlaylistOrder>,
    // What else its menu has, such as "Remove watched videos".
    pub others: Vec<PlaylistAction>,
    pub report: Option<ReportOffer>,
}

#[derive(Clone, Debug)]
pub struct PlaylistAction {
    pub label: String,
    pub question: Option<Question>,
    pub edit: PlaylistEdit,
}

#[derive(Clone, Debug)]
pub struct PlaylistOrder {
    pub name: String,
    pub is_selected: bool,
    pub change: OrderChange,
}

#[derive(Clone, Debug)]
pub enum OrderChange {
    // For everyone, and for good.
    Edit(PlaylistEdit),
    // Only shows it differently.
    View(String),
}

// What the menu of one video in a playlist can do to that playlist.
#[derive(Clone, Debug, Default)]
pub struct RowEdits {
    // Tells it apart from the same video elsewhere in the list.
    pub set_id: Option<String>,
    pub remove: Option<RowEdit>,
    pub to_top: Option<RowEdit>,
    pub to_bottom: Option<RowEdit>,
    pub others: Vec<RowEdit>,
}

#[derive(Clone, Debug)]
pub struct RowEdit {
    pub label: String,
    pub edit: PlaylistEdit,
}

impl PlaylistRights {
    pub(crate) fn read(id: &str, response: &Value) -> Self {
        let header = &response["header"];
        let old = &header["playlistHeaderRenderer"];
        let side = find(&response["sidebar"], "playlistSidebarPrimaryInfoRenderer").unwrap_or(&Value::Null);
        let list = find(&response["contents"], "playlistVideoListRenderer").unwrap_or(&Value::Null);
        let is_permanent = PERMANENT.contains(&id);

        let is_editable = [&old["isEditable"], &list["isEditable"]].into_iter().any(|flag| *flag == true);
        let has_forms = !side["titleForm"].is_null() || !side["privacyForm"].is_null();
        let can_reorder = list["canReorder"] == true;
        let items: Vec<_> = [header, &side["menu"]].into_iter().flat_map(menu_items).collect();

        let description = find(&side["descriptionForm"], "value").and_then(text);
        let mut orders = read_orders(id, response);
        if orders.is_empty() && can_reorder {
            let order = |(name, order): (&str, u32)| PlaylistOrder {
                name: name.to_owned(),
                is_selected: false,
                change: OrderChange::Edit(PlaylistEdit::order(id, order)),
            };
            orders = ORDERS.map(order).into();
        }
        Self {
            can_edit: !is_permanent && (is_editable || has_forms),
            can_reorder,
            can_remove: is_editable,
            delete: read_deletion(old, &items).filter(|_| !is_permanent),
            privacy: read_privacy(old, side),
            is_saved: read_saved(id, header).filter(|_| !is_permanent && !is_editable && !id.starts_with(MIX)),
            description: description
                .or_else(|| text(&response["metadata"]["playlistMetadataRenderer"]["description"]))
                .unwrap_or_default(),
            orders,
            others: read_others(id, &items),
            report: [header, &side["menu"]].into_iter().find_map(ReportOffer::read),
        }
    }
}

fn read_deletion(header: &Value, items: &[MenuItem]) -> Option<Question> {
    let deletes = |item: &&MenuItem| {
        ["deletePlaylistEndpoint", "deletePlaylistServiceEndpoint"]
            .iter()
            .any(|name| find(item.command, name).is_some())
    };
    match items.iter().find(deletes) {
        Some(item) => Some(Question::read(item.command).unwrap_or_default()),
        None => (header["editableDetails"]["canDelete"] == true).then(Question::default),
    }
}

fn read_saved(id: &str, header: &Value) -> Option<bool> {
    let mut toggles = Vec::new();
    for name in ["toggleButtonViewModel", "toggleButtonRenderer"] {
        find_all(header, name, &mut toggles);
    }
    let saves = |toggle: &&Value| {
        let mut likes = Vec::new();
        find_all(toggle, "likeEndpoint", &mut likes);
        // Without an account the button only asks to sign in.
        likes.iter().any(|like| like["target"]["playlistId"] == id)
            || find(&toggle["defaultButtonViewModel"], "iconName").is_some_and(|icon| *icon == "PLAYLIST_ADD")
    };
    toggles.into_iter().find(saves).map(|toggle| toggle["isToggled"] == true)
}

fn read_privacy(header: &Value, side: &Value) -> Option<Privacy> {
    if let Some(name) = header["privacy"].as_str() {
        return Privacy::read(name);
    }
    let mut entries = Vec::new();
    find_all(&side["privacyForm"], "privacyDropdownItemRenderer", &mut entries);
    let chosen = entries.into_iter().find(|entry| entry["isSelected"] == true)?;
    Privacy::read(chosen["icon"]["iconType"].as_str()?.strip_prefix("PRIVACY_")?)
}

fn read_orders(id: &str, response: &Value) -> Vec<PlaylistOrder> {
    let mut menus = Vec::new();
    for part in [&response["header"], &response["contents"], &response["sidebar"]] {
        find_all(part, "sortFilterSubMenuRenderer", &mut menus);
    }
    let entries = menus.into_iter().flat_map(|menu| array(&menu["subMenuItems"]));
    entries.filter_map(|entry| PlaylistOrder::read(id, entry)).collect()
}

impl PlaylistOrder {
    fn read(id: &str, entry: &Value) -> Option<Self> {
        let command =
            [&entry["serviceEndpoint"], &entry["navigationEndpoint"]].into_iter().find(|it| it.is_object())?;
        let change = match PlaylistEdit::read(command) {
            Some(edit) if edit.playlist() == id => OrderChange::Edit(edit),
            Some(_) => return None,
            None => OrderChange::View(text(&command["browseEndpoint"]["params"])?),
        };
        Some(Self { name: text(&entry["title"])?, is_selected: entry["selected"] == true, change })
    }
}

fn read_others(id: &str, items: &[MenuItem]) -> Vec<PlaylistAction> {
    let mut others: Vec<PlaylistAction> = Vec::new();
    for item in items {
        let Some(edit) = PlaylistEdit::read(item.command).filter(|edit| edit.playlist() == id) else { continue };
        // The header and the column beside it can have the same menu.
        if others.iter().all(|other| other.edit != edit) {
            others.push(PlaylistAction { label: item.label.clone(), question: Question::read(item.command), edit });
        }
    }
    others
}

impl RowEdits {
    pub(crate) fn read(id: &str, row: &Value) -> Self {
        let old = &row["playlistVideoRenderer"];
        let new = &row["lockupViewModel"]["metadata"]["lockupMetadataViewModel"]["menuButton"];
        let mut edits = Self { set_id: text(&old["setVideoId"]), ..Self::default() };
        for item in [&old["menu"], new].into_iter().flat_map(menu_items) {
            let Some(edit) = PlaylistEdit::read(item.command).filter(|edit| edit.playlist() == id) else { continue };
            if edits.set_id.is_none() {
                edits.set_id = find(item.command, "setVideoId").and_then(text);
            }
            let slot = match edit.action() {
                "ACTION_REMOVE_VIDEO" | "ACTION_REMOVE_VIDEO_BY_VIDEO_ID" => &mut edits.remove,
                "ACTION_MOVE_VIDEO_BEFORE" => &mut edits.to_top,
                "ACTION_MOVE_VIDEO_AFTER" => &mut edits.to_bottom,
                _ => {
                    edits.others.push(RowEdit { label: item.label, edit });
                    continue;
                }
            };
            *slot = Some(RowEdit { label: item.label, edit });
        }
        edits
    }
}

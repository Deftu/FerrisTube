pub use ferristube_ui::{CreateLink, create_links};
use gpui::SharedString;

use crate::browser::open_in_browser;
use crate::page_menu::MenuEntry;

pub fn create_menu(channel_id: Option<SharedString>) -> Vec<MenuEntry> {
    let entry = |CreateLink { icon, label, url }| {
        MenuEntry::new(icon, label, move |_, cx| open_in_browser(&url, cx)).on_website()
    };
    create_links(channel_id).map(entry).collect()
}

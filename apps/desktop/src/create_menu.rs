use gpui::SharedString;

use crate::browser::open_in_browser;
use crate::icons::Icon;
use crate::page_menu::MenuEntry;

const UPLOAD: &str = "https://www.youtube.com/upload";
const GO_LIVE: &str = "https://www.youtube.com/livestreaming";

pub struct CreateLink {
    pub icon: Icon,
    pub label: &'static str,
    pub url: SharedString,
}

// What the website's Create button offers. It only works there.
pub fn create_links(channel_id: Option<SharedString>) -> impl Iterator<Item = CreateLink> {
    let post = channel_id.map(|id| {
        let url = format!("https://www.youtube.com/channel/{id}/posts?show_create_dialog=1").into();
        CreateLink { icon: Icon::Edit, label: "Create post", url }
    });
    let upload = CreateLink { icon: Icon::YourVideos, label: "Upload video", url: UPLOAD.into() };
    let live = CreateLink { icon: Icon::Live, label: "Go live", url: GO_LIVE.into() };
    [upload, live].into_iter().chain(post)
}

pub fn create_menu(channel_id: Option<SharedString>) -> Vec<MenuEntry> {
    let entry = |CreateLink { icon, label, url }| {
        MenuEntry::new(icon, label, move |_, cx| open_in_browser(&url, cx)).on_website()
    };
    create_links(channel_id).map(entry).collect()
}

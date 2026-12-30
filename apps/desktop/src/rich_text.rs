use std::rc::Rc;

use ferristube_innertube::{RichText, Target};
use ferristube_ui::rich_text::rich_text as linked_text;
pub use ferristube_ui::rich_text::{LinkedText, OnMenu, OnOpen};
use gpui::{App, Context, ElementId, EventEmitter, Pixels, Point, Window};

use crate::browser::open_in_browser;
use crate::context_menu::ContextMenu;
use crate::navigation::{PageEvent, Place};
use crate::streamer::{Streamer, without_me};

pub fn rich_text(id: ElementId, text: &RichText, on_open: OnOpen) -> LinkedText {
    linked_text(id, text, on_open).changed(|text, cx| without_me(text, cx.global::<Streamer>().hidden()?))
}

// Opens what a link leads to, in the app if it has a page for it.
pub fn follow<T: EventEmitter<PageEvent>>(target: &Target, cx: &mut Context<T>) {
    match (Place::of(target), target) {
        (Some(place), _) => cx.emit(PageEvent::Go(place)),
        (None, Target::Web(url)) => open_in_browser(url, cx),
        (None, _) => {}
    }
}

// For the links in a view that tells its page about them.
pub fn page_links<T: EventEmitter<PageEvent>>(cx: &Context<T>) -> (OnOpen, OnMenu) {
    let (opened, asked) = (cx.weak_entity(), cx.weak_entity());
    let on_open = move |target: &Target, _: &mut Window, cx: &mut App| {
        let _ = opened.update(cx, |_, cx| follow(target, cx));
    };
    let on_menu = move |target: &Target, position: Point<Pixels>, _: &mut Window, cx: &mut App| {
        let _ = asked.update(cx, |_, cx| cx.emit(PageEvent::Menu(link_menu(target, position))));
    };
    (Rc::new(on_open), Rc::new(on_menu))
}

pub fn link_menu(target: &Target, position: Point<Pixels>) -> ContextMenu {
    match target {
        Target::Web(url) => match Place::at(url) {
            Some(Place::Video { video_id, start, playlist, comment }) => {
                let place = Place::Video { video_id: video_id.clone(), start, playlist, comment };
                ContextMenu::video(position, place, &video_id, None)
            }
            _ => ContextMenu::link(position, url.clone()),
        },
        Target::Video { video_id, start } => {
            let place = Place::Video { video_id: video_id.clone(), start: *start, playlist: None, comment: None };
            ContextMenu::video(position, place, video_id, None)
        }
        Target::Short(link) => ContextMenu::video(position, Place::Short(Some(link.clone())), &link.video_id, None),
        Target::Channel(id) => ContextMenu::channel(position, id),
        Target::Post(link) => ContextMenu::link(position, link.url()),
        Target::Search(query) => {
            let tag = query.trim_start_matches('#');
            ContextMenu::link(position, format!("https://www.youtube.com/hashtag/{tag}"))
        }
    }
}

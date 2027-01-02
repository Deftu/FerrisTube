use std::rc::Rc;

use ferristube_backend::{Word, word};
use ferristube_links_sys::{CAN_SHARE, share};
use ferristube_text as text;
use ferristube_ui::icons::Icon;
use gpui::{App, ClipboardItem, Context, EventEmitter, SharedString, Window};

use crate::destination::{Destination, PageEvent};
use crate::sheet::{Entry, Menu};

// What can be done with a page's own address.
pub fn offer_page<T: EventEmitter<PageEvent>>(title: SharedString, address: String, cx: &mut Context<T>) {
    let entries = page_entries(&title, address, cx);
    cx.emit(PageEvent::Menu(Menu { title: Some(title), entries, ..Menu::default() }));
}

pub fn page_entries<T: EventEmitter<PageEvent>>(title: &SharedString, address: String, cx: &Context<T>) -> Vec<Entry> {
    let mut entries = Vec::with_capacity(3);
    if CAN_SHARE {
        let (page, title, address) = (cx.weak_entity(), title.clone(), address.clone());
        let act = move |_: &mut Window, cx: &mut App| {
            if let Err(error) = share(Some(&title), &address) {
                log::warn!("sharing: {error:#}");
                let _ = page.update(cx, |_, cx| cx.emit(PageEvent::Say(text::phone::SHARE_FAILED.get().into())));
            }
        };
        entries.push(Entry::new(Icon::Share, word(Word::Share, cx), Rc::new(act)));
    }
    let (page, copied) = (cx.weak_entity(), address.clone());
    let copy = move |_: &mut Window, cx: &mut App| {
        cx.write_to_clipboard(ClipboardItem::new_string(copied.clone()));
        let _ = page.update(cx, |_, cx| cx.emit(PageEvent::Say(text::common::LINK_COPIED.get().into())));
    };
    entries.push(Entry::new(Icon::Copy, text::common::COPY_LINK.get(), Rc::new(copy)));
    let page = cx.weak_entity();
    let open = move |_: &mut Window, cx: &mut App| {
        let go = PageEvent::Go(Destination::Outside(address.clone()));
        let _ = page.update(cx, |_, cx| cx.emit(go));
    };
    entries.push(Entry::new(Icon::External, text::common::OPEN_IN_BROWSER.get(), Rc::new(open)));
    entries
}

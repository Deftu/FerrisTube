use std::iter::once;
use std::sync::Arc;

use ferristube_downloads::{ExportKind, Item};
use ferristube_innertube::Question;
use ferristube_ui::downloads::{megabytes, title};
use gpui::{App, Context, Entity, Window};

use crate::confirm::Confirm;
use crate::downloads::DownloadList;
use crate::extensions::Extensions;
use crate::icons::Icon;
use crate::navigation::Place;
use crate::page_menu::MenuEntry;

// What there is to do with a finished download.
pub fn saved_menu<T: 'static>(
    item: &Arc<Item>,
    confirm: &Entity<Confirm>,
    cx: &Context<T>,
    go: fn(&mut T, Place, &mut Window, &mut Context<T>),
) -> Vec<MenuEntry> {
    let id = item.id;
    let list = DownloadList::of(cx);
    let link = |icon, label: &'static str, place: Place| {
        let this = cx.weak_entity();
        MenuEntry::new(icon, label, move |window, cx| {
            let _ = this.update(cx, |this, cx| go(this, place.clone(), window, cx));
        })
    };
    let export = |icon, label: &'static str, kind| {
        let list = list.clone();
        MenuEntry::new(icon, label, move |_, cx| list.update(cx, |list, cx| list.ask_to_export(id, kind, cx)))
    };
    let mut files = Vec::new();
    if list.read(cx).export_of(id).is_none() {
        if item.quality.is_some() {
            files.push(export(Icon::Download, "Save as a video file", ExportKind::Video));
        }
        files.push(export(Icon::Music, "Save as an audio file", ExportKind::Audio));
    }
    if !list.read(cx).is_updating(id) {
        let list = list.clone();
        let update = move |_: &mut Window, cx: &mut App| list.update(cx, |list, cx| list.update_details(id, cx));
        files.push(MenuEntry::new(Icon::Replay, "Update details", update));
    }
    let folder = list.read(cx).downloads().folder(id);
    files.push(MenuEntry::new(Icon::Folder, "Show folder", move |_, cx| cx.reveal_path(&folder)));
    let files = files.into_iter().enumerate();
    let files = files.map(|(index, entry)| if index == 0 { entry.starting_group() } else { entry });
    let watch = link(Icon::External, "Watch on YouTube", Place::video(id.to_string()));
    let (item, confirm) = (item.clone(), confirm.clone());
    let remove = MenuEntry::new(Icon::Delete, "Remove", move |window, cx| ask_to_remove(&item, &confirm, window, cx));
    once(link(Icon::Play, "Play", Place::Saved(id.to_string())))
        .chain(files)
        .chain([watch.starting_group(), remove.starting_group()])
        .collect()
}

pub fn ask_to_remove(item: &Item, confirm: &Entity<Confirm>, window: &mut Window, cx: &mut App) {
    let is_better = cx.global::<Extensions>().has_better_titles();
    let question = Question {
        title: "Remove this download?".into(),
        lines: vec![title(item, is_better), format!("This deletes {} from your computer.", megabytes(item.saved))],
        answer: "Remove".into(),
    };
    let (list, id) = (DownloadList::of(cx), item.id);
    let act = move |_: &mut Window, cx: &mut App| list.update(cx, |list, cx| list.remove(id, cx));
    confirm.update(cx, |confirm, cx| confirm.ask(question, act, window, cx));
}

use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};

use ferristube_cast::{Tv, TvId};
use ferristube_ui::icons::Icon;
use gpui::prelude::*;
use gpui::{App, Context, Entity, SharedString, Subscription, Window};

use super::tvs::Looking;
use super::{Computers, NEEDS_NETWORK, Target, settings_entry};
use crate::sheet::{Act, Entry, Menu, Sheet};
use crate::tv_form::TvForm;

// Apart from the sheets of others, which count from 0.
static SHEETS: AtomicU64 = AtomicU64::new(1 << 32);

// "Play on", with every TV that turns up. Exists as long as the sheet is open, and the network is searched that long.
pub struct PlaySheet {
    computers: Entity<Computers>,
    id: u64,
    // What plays here can't go to a TV.
    is_download: bool,
    _changes: Subscription,
}

impl PlaySheet {
    pub fn open(computers: Entity<Computers>, is_download: bool, cx: &mut App) {
        computers.update(cx, |computers, cx| {
            computers.look_for_all();
            if !is_download {
                computers.look_for_tvs(cx);
            }
        });
        let sheet = cx.new(|cx| {
            cx.on_release(move |this: &mut Self, cx| {
                if !is_download {
                    this.computers.update(cx, Computers::stop_looking_for_tvs);
                }
            })
            .detach();
            let changes = cx.observe(&computers, |this: &mut Self, _, cx| {
                let menu = this.menu(cx);
                Sheet::renew_open(menu, cx);
            });
            Self { computers, id: SHEETS.fetch_add(1, Ordering::Relaxed), is_download, _changes: changes }
        });
        let menu = sheet.update(cx, |sheet, cx| sheet.menu(cx));
        Sheet::ask(menu, cx);
    }

    fn send(&self, target: Target) -> Act {
        let computers = self.computers.downgrade();
        Rc::new(move |_: &mut Window, cx: &mut App| {
            let _ = computers.update(cx, |computers, cx| computers.send_to(target, cx));
        })
    }

    fn menu(&self, cx: &Context<Self>) -> Menu {
        let computers = self.computers.read(cx);
        let stays = self.computers.downgrade();
        let stay = move |_: &mut Window, cx: &mut App| {
            let _ = stays.update(cx, |computers, cx| computers.drop_wish(cx));
        };
        let mut entries = vec![Entry::choice("This phone", true, Rc::new(stay))];
        entries.extend(
            computers.players().map(|device| {
                Entry::new(Icon::Devices, device.name.to_string(), self.send(Target::Computer(device.id)))
            }),
        );
        let mut note = None;
        if !self.is_download {
            entries.extend(computers.tvs().iter().map(|tv| {
                let entry = Entry::new(Icon::Devices, tv.name.to_string(), self.send(Target::Tv(tv.id)));
                match computers.tv_state(tv) {
                    Some(state) => entry.set_to(state),
                    None => entry,
                }
            }));
            let has_found = computers.tvs().iter().any(|tv| !tv.is_linked);
            note = match computers.looking() {
                Looking::NoNetwork => Some("Use Wi-Fi to find TVs nearby. A TV code works anywhere."),
                _ if has_found => None,
                Looking::Early => Some("Looking for TVs..."),
                Looking::Late => Some("No TVs found on your Wi-Fi. Try a TV code."),
            };
            let link = |window: &mut Window, cx: &mut App| TvForm::link(true, window, cx);
            entries.push(Entry::new(Icon::Link, "Link with TV code", Rc::new(link)));
        }
        if computers.is_refused() {
            note = Some(NEEDS_NETWORK);
            entries.push(settings_entry());
        }
        Menu {
            id: Some(self.id),
            title: Some("Play on".into()),
            note: note.map(Into::into),
            entries,
            keeps: Some(cx.entity().into_any()),
            ..Menu::default()
        }
    }
}

// The TVs that are linked by a code, for the settings.
pub fn show_tvs(computers: &Entity<Computers>, cx: &mut App) {
    let all = computers.read(cx);
    let title = Some("Your TVs".into());
    if all.tvs.is_damaged {
        let computers = computers.downgrade();
        let start_over = move |_: &mut Window, cx: &mut App| {
            let _ = computers.update(cx, |computers, cx| computers.forget_tvs(cx));
        };
        let note = Some("Your TVs can't be read. If you start over, you have to link them again.".into());
        let entries = vec![Entry::new(Icon::Delete, "Start over", Rc::new(start_over))];
        return Sheet::ask(Menu { title, note, entries, ..Menu::default() }, cx);
    }
    let linked = all.tvs().iter().filter(|tv| tv.is_linked);
    let mut entries: Vec<_> = linked.map(|tv| tv_entry(tv, all, computers)).collect();
    let note = entries.is_empty().then(|| "They play videos in their own YouTube app.".into());
    let link = |window: &mut Window, cx: &mut App| TvForm::link(false, window, cx);
    entries.push(Entry::new(Icon::Link, "Link with TV code", Rc::new(link)));
    Sheet::ask(Menu { title, note, entries, ..Menu::default() }, cx);
}

fn tv_entry(tv: &Tv, all: &Computers, computers: &Entity<Computers>) -> Entry {
    let (id, name) = (tv.id, SharedString::from(tv.name.to_string()));
    let (computers, title) = (computers.clone(), name.clone());
    let entry =
        Entry::new(Icon::Devices, name, Rc::new(move |_, cx| offer_tv(id, title.clone(), computers.clone(), cx)));
    match all.tv_state(tv) {
        Some(state) => entry.set_to(state),
        None => entry,
    }
}

fn offer_tv(tv: TvId, name: SharedString, computers: Entity<Computers>, cx: &mut App) {
    let is_connected = computers.read(cx).places().iter().any(|(target, _)| *target == Target::Tv(tv));
    let (joining, removing, named) = (computers.clone(), computers, name.clone());
    let join = move |_: &mut Window, cx: &mut App| {
        joining.update(
            cx,
            |computers, cx| {
                if is_connected { computers.leave_tv(cx) } else { computers.join_tv(tv, cx) }
            },
        );
    };
    let rename = move |window: &mut Window, cx: &mut App| TvForm::rename(tv, named.clone(), window, cx);
    let remove = move |_: &mut Window, cx: &mut App| removing.read(cx).remove_tv(tv);
    let join_name = if is_connected { "Disconnect" } else { "Connect" };
    let entries = vec![
        Entry::new(Icon::Devices, join_name, Rc::new(join)),
        Entry::new(Icon::Edit, "Rename", Rc::new(rename)),
        Entry::new(Icon::Delete, "Remove", Rc::new(remove)),
    ];
    Sheet::ask(Menu { title: Some(name), entries, ..Menu::default() }, cx);
}

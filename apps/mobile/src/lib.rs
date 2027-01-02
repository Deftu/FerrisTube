mod account;
mod bell;
mod channel;
mod channel_card;
mod channel_strip;
mod chips;
mod composer;
mod computers;
mod connection;
mod destination;
mod downloads;
mod drafts;
mod fading_line;
mod fault_report;
mod feed_tabs;
mod feed_view;
mod field;
mod home;
mod home_card;
mod keys;
mod language;
mod letters;
mod list_page;
mod listening;
mod motion;
mod not_for_me;
mod notice;
mod notifications_page;
mod on_air;
mod over;
mod own_playlists;
mod pages;
mod piece;
mod play_entries;
mod player;
mod playlist_form;
mod playlist_page;
mod post;
mod press;
mod queue;
mod queue_view;
mod rating;
mod readers;
mod refresh;
mod remote_player;
mod report;
mod search;
mod settings;
mod settings_page;
mod shared_page;
mod sheet;
mod shell;
mod shorts;
mod shorts_shelf;
mod slide_up;
mod small_row;
mod soon;
mod sound_page;
mod stand;
mod strip;
mod subscribe_button;
mod tabs;
mod tone;
mod tools;
mod top_bar;
mod topic_page;
mod touch;
mod trailer;
mod turn;
mod tv_form;
mod updates;
mod user_extensions;
mod video;
mod video_row;
mod watch;
mod wide;
mod you;

use std::sync::Arc;

use anyhow::{Context, Result};
use ferristube_account::Account;
use ferristube_backend::{Backend, Images, KnownWords, watch_for_freezes};
use ferristube_gpui_sys::graphics;
use ferristube_innertube::YouTube;
use ferristube_links_sys::{Start, claim};
use ferristube_phone_sys::{Folders, HAS_STORES, is_published, phone_app, say_cannot_draw, self_update};
use ferristube_ui::fonts;
use ferristube_ui::icons::Assets;
use ferristube_ui::like_motion::LikeAnimations;
use ferristube_update::{KEYS, RELEASES, Source, Version, client_builder};
use futures::channel::mpsc::UnboundedReceiver;
use gpui::prelude::*;
use gpui::{App, Global, WindowOptions};
use reqwest::Client;
use tokio::runtime::Runtime;

use crate::bell::Unseen;
use crate::connection::Connection;
use crate::downloads::DownloadList;
use crate::drafts::Drafts;
use crate::language::Language;
use crate::own_playlists::OwnPlaylists;
use crate::settings::Settings;
use crate::tools::Tools;
use crate::updates::Updates;
use crate::user_extensions::UserExtensions;

pub use computers::Setup as LinkSetup;
pub use computers::TvFinders;
pub use shell::Shell;
pub use updates::Edition;

phone_app!(Assets, start);

pub struct Phone {
    pub folders: Folders,
}

impl Global for Phone {}

fn start(folders: Folders, cx: &mut App) -> Result<()> {
    // Ends with the process, like the app.
    let runtime: &'static Runtime = Box::leak(Box::new(Runtime::new().context("starting the network's threads")?));
    let client = YouTube::client_builder().build()?;
    let youtube = Arc::new(YouTube::new(client.clone(), Account::load(), &folders.cache));
    let backend = Backend { runtime: runtime.handle().clone(), youtube };
    let links = match claim(&folders.files, "") {
        Ok(Start::First(links, _)) => Some(links),
        Ok(Start::PassedOn) => None,
        Err(error) => {
            log::warn!("no links from other apps: {error:#}");
            None
        }
    };
    prepare(backend, client, folders, cx);
    look_for_updates(edition, cx);
    let opened = cx.open_window(WindowOptions::default(), |window, cx| {
        log::info!("the window is open, drawn with {}", graphics(window));
        cx.new(|cx| Shell::new(links, window, cx))
    });
    cx.spawn(async move |_| {
        if let Err(error) = opened.await {
            log::error!("opening the window: {error:#}");
            say_cannot_draw();
        }
    })
    .detach();
    Ok(())
}

// Nothing for a copy that nobody published, as it never looks for updates.
fn edition() -> Option<Edition> {
    if !is_published() {
        return None;
    }
    let source = Source::new(RELEASES, KEYS).inspect_err(|error| log::warn!("no updates: {error:#}")).ok()?;
    let running = Version::parse(env!("CARGO_PKG_VERSION")).ok()?;
    Some(Edition { source, client: client_builder(), running, own: self_update(), has_stores: HAS_STORES })
}

// What the pages need before the first of them opens.
pub fn prepare(backend: Backend, client: Client, folders: Folders, cx: &mut App) {
    let images = Images { runtime: backend.runtime.clone(), client: client.clone() };
    cx.set_http_client(Arc::new(images));
    watch_for_freezes(cx);
    fonts::load(cx);
    field::bind_keys(cx);
    computers::bind_keys(cx);
    backend.forget({
        let youtube = backend.youtube.clone();
        async move { youtube.prepare().await }
    });
    let words = folders.cache.join("words.json");
    cx.set_global(Phone { folders });
    cx.set_global(backend);
    cx.set_global(Settings::load(cx));
    ferristube_log::detail_until(cx.global::<Settings>().detailed_log_until);
    Language::follow(cx);
    KnownWords::start(words, cx);
    LikeAnimations::start(cx);
    Tools::start(&client, cx);
    UserExtensions::start(cx);
    cx.set_global(Unseen::default());
    Drafts::load(cx);
    OwnPlaylists::start(cx);
    Connection::start(cx);
    DownloadList::start(cx);
    Updates::start(cx);
    Settings::tell_appearance(cx);
    Settings::show_appearance(cx.window_appearance(), cx);
}

// Before the window opens. `find` may block, and says nothing for a copy that never looks for updates.
pub fn look_for_updates(find: impl FnOnce() -> Option<Edition> + Send + 'static, cx: &mut App) {
    Updates::of(cx).update(cx, |updates, _| updates.look_with(find));
}

pub type SharedLinks = UnboundedReceiver<String>;

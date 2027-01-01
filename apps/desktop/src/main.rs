#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod account_menu;
mod app_icon;
mod artist_panel;
mod autoscroll;
mod background;
mod backup;
mod browser;
mod buttons;
mod card_deeds;
mod card_details;
mod card_hover;
mod card_list;
mod card_margin;
mod card_state;
mod cards;
mod channel_about;
mod channel_header;
mod channel_page;
mod clean_link;
mod cleanup_page;
mod clips;
mod collaborators;
mod comments_view;
mod confirm;
mod context_menu;
mod create_menu;
mod desktop_notifications;
mod devices;
mod dialog;
mod discord;
mod download_dialog;
mod download_progress;
mod downloads;
mod downloads_button;
mod downloads_page;
mod downloads_panel;
mod emoji_picker;
mod exact_dates;
mod explore_page;
mod extensions;
mod feed_heading;
mod feed_page;
mod feed_row;
mod feed_view;
mod feel;
mod find;
mod focus_scope;
mod focus_scroll;
mod form;
mod former_extension;
mod game_card;
mod guide;
mod guide_explore;
mod history_column;
mod info_cards;
mod key_hint;
mod key_press;
mod keymap;
mod left_off;
mod library;
mod media_controls;
mod member_badge;
mod menu_bar;
mod navigation;
mod notifications_panel;
mod on_top;
mod overlay;
mod page_change;
mod page_direction;
mod page_menu;
mod past_searches;
mod picture_viewer;
mod placeholder;
mod player;
mod playlist_form;
mod playlist_page;
mod popover;
mod post_card;
mod post_deeds;
mod post_page;
mod preferences;
mod queue;
mod report_dialog;
mod rich_text;
mod root;
mod row_drag;
mod scroll_place;
mod scrollbar;
mod search_field;
mod search_page;
mod secrets;
mod selection;
mod settings;
mod settings_page;
mod share_dialog;
mod shortcut_editor;
mod shortcuts;
mod shortcuts_dialog;
mod shorts_page;
mod slider;
mod small_card;
mod start_page;
mod streamer;
mod stretch;
mod strip;
mod subscribe_button;
mod summary;
mod tooltip;
mod top_bar;
mod trailer_card;
mod updates;
mod user_extensions;
mod video_tile;
mod voice_search;
mod watch_page;
mod why_dialog;
mod your_data;

use std::path::PathBuf;
use std::process::exit;
use std::sync::Arc;
use std::{env, thread};

use anyhow::Result;
use ferristube_account::{Account, delete_leftover_profile, run_sign_in, sign_in_request};
use ferristube_backend::{self as backend, KnownWords, accounts, saved_playback};
use ferristube_cast::{Mdns, Ssdp};
use ferristube_downloads::Disk;
use ferristube_gpui_sys::{Showing, titlebar};
use ferristube_innertube::YouTube;
use ferristube_links_sys::{Registry, Start, claim};
use ferristube_ui::{argb, fonts, icons, images, motion, text_input, theme};
use futures::channel::mpsc::unbounded;
use futures::stream::{Stream, select};
use gpui::prelude::*;
use gpui::{App, Bounds, WindowBounds, WindowOptions, px, size};
use gpui_platform::application;
use reqwest::redirect::Policy;
use tokio::runtime::Builder;

use crate::backend::{Backend, Images, shut_down};
use crate::background::{Background, IS_SUPPORTED as CAN_RUN_IN_BACKGROUND};
use crate::browser::{Links, first_link, link_to_show, package_path};
use crate::devices::{Devices, profile_for_others, usual_setup};
use crate::downloads::DownloadList;
use crate::extensions::Extensions;
use crate::feel::{Feel, SMALLEST_WINDOW, START_FLAG};
use crate::icons::Assets;
use crate::navigation::Place;
use crate::preferences::Preferences;
use crate::root::Root;
use crate::secrets::{Secrets, Store};
use crate::settings::{Folders, Settings};
use crate::theme::Theme;
use crate::updates::Updates;
use crate::voice_search::VoiceModel;
use crate::your_data::{Forget, YourData, usual_setup as usual_data};

// By which a desktop finds the app's name and icon: its desktop file has the same name.
const APP_ID: &str = "dev.deftu.FerrisTube";

fn main() -> Result<()> {
    if let Some(request) = sign_in_request(env::args_os()) {
        run_sign_in(request);
        return Ok(());
    }
    env_logger::Builder::new().parse_filters(&env::var("RUST_LOG").unwrap_or_else(|_| "warn".into())).init();

    if let Some(request) = your_data::request(env::args_os()) {
        exit(Forget::of_this_program()?.run(request));
    }

    // Another program waits for its link to open, so all of this comes before the slow parts.
    let folders = Folders::find()?;
    let settings = Settings::load(&folders);
    let Some(first) = first_link(Registry::SYSTEM, &settings.links) else { return Ok(()) };
    let links = match claim(&folders.settings, &first) {
        Ok(Start::First(links)) => links,
        Ok(Start::PassedOn) => return Ok(()),
        Err(error) => {
            log::warn!("this doesn't share links with other starts: {error:#}");
            unbounded().1
        }
    };

    let runtime = Builder::new_multi_thread().worker_threads(4).enable_all().build()?;
    let client = YouTube::client_builder().build()?;
    let direct = YouTube::client_builder().redirect(Policy::none()).build()?;
    let youtube = Arc::new(YouTube::new(client.clone(), Account::load(), &folders.cache));
    let backend = Backend { runtime: runtime.handle().clone(), youtube };
    backend.forget({
        let youtube = backend.youtube.clone();
        async move { youtube.prepare().await }
    });

    let profile = folders.sign_in.clone();
    thread::spawn(move || {
        delete_leftover_profile(&profile);
        delete_leftover_profile(&profile_for_others(&profile));
    });

    let images = Images { runtime: runtime.handle().clone(), client: client.clone() };
    let app = application().with_assets(Assets).with_http_client(Arc::new(images));
    app.on_reopen(menu_bar::reopen);
    // Not every system gives a link to the program as an argument.
    let (opener, opened) = unbounded();
    let saved_links = settings.links.clone();
    app.on_open_urls(move |links| {
        for link in links {
            if let Some(link) = link_to_show(Registry::SYSTEM, &saved_links, link) {
                let _ = opener.unbounded_send(link);
            }
        }
    });
    let links = select(links, opened);
    let data = usual_data()?;
    app.run(move |cx| {
        fonts::load(cx);
        cx.set_global(settings);
        let words = folders.cache.join("words.json");
        cx.set_global(folders);
        cx.set_global(backend);
        Feel::prepare(cx);
        Preferences::start(cx);
        KnownWords::start(words, cx);
        Secrets::start(Store::System, cx);
        Extensions::start(&client, &direct, cx);
        Links::start(Registry::SYSTEM, cx);
        DownloadList::start(Disk::default(), cx);
        Devices::start(usual_setup(), cx);
        Devices::start_tvs(vec![Arc::new(Mdns), Arc::new(Ssdp { only: None })], cx);
        VoiceModel::start(&client, cx);
        YourData::start(data, cx);
        Updates::start(|| None, cx);
        // Only what is beside the clock shows then.
        let is_hidden = first == START_FLAG && cx.global::<Settings>().keeps_running && CAN_RUN_IN_BACKGROUND;
        open_window(Place::at(&first), package_path(&first), is_hidden, links, cx);
    });
    shut_down(runtime);
    your_data::let_go();
    Ok(())
}

fn open_window(
    first: Option<Place>,
    package: Option<PathBuf>,
    is_hidden: bool,
    links: impl Stream<Item = String> + Unpin + 'static,
    cx: &mut App,
) {
    let is_shown_at_once = Feel::is_shown_at_once(is_hidden, cx);
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(Bounds::centered(None, size(px(1440.0), px(900.0)), cx))),
        window_min_size: Some(SMALLEST_WINDOW),
        titlebar: Some(titlebar("FerrisTube")),
        // GPUI slows unfocused windows down to 30 frames a second by default.
        inactive_frame_interval: None,
        app_id: Some(APP_ID.into()),
        app_owns_titlebar_drag: true,
        show: is_shown_at_once,
        ..Default::default()
    };
    cx.open_window(options, move |window, cx| {
        let main = window.window_handle().window_id();
        menu_bar::start(window.window_handle(), cx);
        cx.on_window_closed(move |cx, closed| {
            if closed == main {
                cx.quit();
            }
        })
        .detach();
        cx.set_global(Theme::chosen(cx.global::<Settings>().appearance, window.appearance(), cx));
        cx.global::<Settings>().app_icon.restore(window, cx);
        Feel::start(Registry::SYSTEM, window, cx);
        if !is_shown_at_once {
            Feel::place(window, if is_hidden { Showing::Hidden } else { Showing::Usual }, cx);
        }
        cx.new(|cx| {
            let mut root = Root::new(first, window, cx);
            root.listen(links, window, cx);
            if let Some(package) = package {
                root.offer_extension(package, window, cx);
            }
            Background::start(window, cx);
            root
        })
    })
    .detach();
    if !is_hidden {
        cx.activate(true);
    }
}

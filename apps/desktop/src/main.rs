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
mod fault_report;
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
mod saved_windows;
mod scroll_place;
mod scrollbar;
mod search_field;
mod search_page;
mod secrets;
mod selection;
mod settings;
mod settings_page;
mod share_dialog;
mod shelf;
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
mod way;
mod why_dialog;
mod your_data;

use std::ffi::OsString;
use std::path::PathBuf;
use std::process::exit;
use std::sync::Arc;
use std::time::Duration;
use std::{env, thread};

use anyhow::Result;
use ferristube_account::{Account, delete_leftover_profile, run_sign_in, sign_in_request};
use ferristube_backend::{self as backend, KnownWords, accounts, saved_playback, watch_for_freezes};
use ferristube_cast::{Mdns, Ssdp};
use ferristube_downloads::Disk;
use ferristube_gpui_sys::{Showing, graphics, run_until_end, titlebar};
use ferristube_innertube::YouTube;
use ferristube_links_sys::{Claim, Registry, Start, claim};
use ferristube_ui::like_motion::LikeAnimations;
use ferristube_ui::{argb, fonts, icons, images, motion, text_input, theme};
use ferristube_update::{Edition, KEYS, RELEASES, Source, TakenBack, Version};
use ferristube_update_sys::{Begin, Copy, Finish, Sign, Update, Waiting, begin};
use futures::channel::mpsc::unbounded;
use futures::stream::{Stream, select};
use gpui::prelude::*;
use gpui::{App, Bounds, Window, WindowBounds, WindowOptions, px, size};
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
// A new version that runs for this long is fine.
const SETTLED: Duration = Duration::from_secs(10);

fn main() {
    if let Some(request) = sign_in_request(env::args_os()) {
        return run_sign_in(request);
    }
    let filters = env::var("RUST_LOG").unwrap_or_else(|_| "warn".into());
    let terminal = env_logger::Builder::new().parse_filters(&filters).build();
    let level = terminal.filter();
    ferristube_log::start(terminal, level);
    if let Err(error) = run() {
        log::error!("FerrisTube can't start: {error:#}");
        ferristube_log::close();
        exit(1);
    }
    ferristube_log::close();
}

fn run() -> Result<()> {
    if let Some(request) = your_data::request(env::args_os()) {
        exit(Forget::of_this_program()?.run(request));
    }

    // Another program waits for its link to open, so all of this comes before the slow parts.
    let folders = Folders::find()?;
    let mut settings = Settings::load(&folders);
    ferristube_log::detail_until(settings.detailed_log_until);
    let Some(first) = first_link(Registry::SYSTEM, &settings.links) else { return Ok(()) };
    let beginning = begin();
    let (links, claim) = match claim(&folders.settings, &first) {
        Ok(Start::First(links, claim)) => (links, Some(claim)),
        Ok(Start::PassedOn) => {
            if let Begin::Updated(sign) = beginning {
                sign.passed_on();
            }
            return Ok(());
        }
        Err(error) => {
            log::warn!("this doesn't share links with other starts: {error:#}");
            (unbounded().1, None)
        }
    };
    // Only now, because a start that passes on its link isn't worth a file.
    ferristube_log::open(folders.logs.clone(), env!("CARGO_PKG_VERSION"));
    let saved = folders.settings.clone();
    let finish = move |update: Update, arguments: Vec<OsString>| {
        let is_hidden = arguments.first().is_some_and(|argument| argument == START_FLAG);
        let let_go = Box::new(|| claim.into_iter().for_each(Claim::let_go));
        update.finish(Finish { settings: &saved, arguments, is_hidden, let_go });
    };
    let running = Version::parse(env!("CARGO_PKG_VERSION"))?;
    let failed = folders.failed_update();
    let (sign, taken_back) = match beginning {
        Begin::Usual => {
            let mut now_failed = None;
            match Update::waiting(&folders.cache.join("updates"), &folders.settings, &running) {
                Waiting::Ready(update) => {
                    finish(update, env::args_os().skip(1).collect());
                    return Ok(());
                }
                Waiting::SettingsBack => settings = Settings::load(&folders),
                Waiting::Failed(taken_back) => {
                    if let Err(error) = taken_back.keep(&failed) {
                        log::error!("only this start tells of the failed update: {error}");
                    }
                    now_failed = Some(taken_back);
                }
                Waiting::Busy => return Ok(()),
                Waiting::Nothing => {}
            }
            (None, now_failed.or_else(|| TakenBack::read(&failed, &running)))
        }
        Begin::Updated(sign) => {
            log::info!("this version was just put in");
            (Some(sign), TakenBack::read(&failed, &running))
        }
        Begin::WentBack(note) => {
            let taken_back = note.take(&failed);
            log::error!("FerrisTube {} couldn't be installed: {:?}", taken_back.version, taken_back.why);
            // A note can be left over from before that version was installed after all.
            (None, Some(taken_back).filter(|taken_back| taken_back.version.cmp_precedence(&running).is_gt()))
        }
    };
    let last_sign = sign.clone();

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
    let start = move |cx: &mut App| {
        watch_for_freezes(cx);
        fonts::load(cx);
        cx.set_global(settings);
        let words = folders.cache.join("words.json");
        cx.set_global(folders);
        cx.set_global(backend);
        Feel::prepare(cx);
        Preferences::start(cx);
        KnownWords::start(words, cx);
        LikeAnimations::start(cx);
        Secrets::start(Store::System, cx);
        Extensions::start(&client, &direct, cx);
        Links::start(Registry::SYSTEM, cx);
        DownloadList::start(Disk::default(), cx);
        Devices::start(usual_setup(), cx);
        Devices::start_tvs(vec![Arc::new(Mdns), Arc::new(Ssdp { only: None })], cx);
        VoiceModel::start(&client, cx);
        YourData::start(data, cx);
        Updates::start(running.clone(), taken_back, || edition(running), cx);
        // Only what is beside the clock shows then.
        let is_hidden = first == START_FLAG && cx.global::<Settings>().keeps_running && CAN_RUN_IN_BACKGROUND;
        open_window(Place::at(&first), package_path(&first), is_hidden, links, sign, cx);
    };
    // Nothing may come after it: on a Mac, this never returns.
    run_until_end(app, start, || {
        log::info!("the app ends");
        shut_down(runtime);
        if let Some(sign) = last_sign {
            sign.give();
        }
        your_data::let_go();
        if let Some((update, arguments)) = Update::take() {
            finish(update, arguments);
        }
        ferristube_log::close();
    });
    Ok(())
}

// Nothing for a copy that never looks for updates.
fn edition(running: Version) -> Option<Edition> {
    let copy = Copy::find()?;
    let source = Source::new(RELEASES, KEYS).inspect_err(|error| log::info!("no updates: {error:#}")).ok()?;
    Some(copy.edition(source, running, START_FLAG))
}

fn open_window(
    first: Option<Place>,
    package: Option<PathBuf>,
    is_hidden: bool,
    links: impl Stream<Item = String> + Unpin + 'static,
    sign: Option<Sign>,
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
    let opened = cx.open_window(options, move |window, cx| {
        log::info!("the window is open, drawn with {}", graphics(window));
        if let Some(sign) = sign {
            tell_that_it_runs(sign, is_hidden, window, cx);
        }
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
    });
    cx.spawn(async move |_| {
        if let Err(error) = opened.await {
            // It would run on unseen, and take the links of every later start.
            log::error!("the window didn't open: {error:#}");
            ferristube_log::close();
            exit(1);
        }
    })
    .detach();
    if !is_hidden {
        cx.activate(true);
    }
}

fn tell_that_it_runs(sign: Sign, is_hidden: bool, window: &Window, cx: &App) {
    if is_hidden {
        sign.drawn();
    } else {
        let sign = sign.clone();
        window.on_next_frame(move |_, _| sign.drawn());
    }
    let executor = cx.background_executor().clone();
    cx.background_spawn(async move {
        loop {
            executor.timer(SETTLED).await;
            if sign.give() {
                break;
            }
        }
    })
    .detach();
}

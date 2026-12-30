use std::rc::Rc;

use anyhow::Result;
use ferristube_innertube::{PageLink, page_link};
use ferristube_links_sys::{CAN_SHARE, Registry, share};
use ferristube_ui::icons::Icon;
use ferristube_ui::images::RecentImages;
use ferristube_ui::theme::{Appearance, Theme};
use futures::StreamExt;
use gpui::prelude::*;
use gpui::{
    AnyElement, App, BackGestureEvent, BackGesturePhase, ClipboardItem, Context, Entity, SharedString, StyleRefinement,
    Subscription, Task, Window, div, px,
};
use url::Url;

use crate::SharedLinks;
use crate::home::{Home, HomeEvent};
use crate::notice::Notice;
use crate::player::{Player, PlayerEvent};
use crate::sheet::{Entry, Sheet};
use crate::soon::message;
use crate::tabs::{TABS, Tab, tab_bar};
use crate::video::Video;

// How far a page follows the back gesture before the finger lets go.
const LEANS: f32 = 0.35;

// The tabs and their pages, with the video over them.
pub struct Shell {
    tab: Tab,
    home: Entity<Home>,
    player: Entity<Player>,
    sheet: Entity<Sheet>,
    notice: Entity<Notice>,
    images: Entity<RecentImages>,
    back: Option<Back>,
    _links: Option<Task<()>>,
    _subscriptions: [Subscription; 4],
}

// What the back gesture leaves, decided as it begins.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Back {
    Sheet,
    Player,
    Tab,
}

impl Shell {
    pub fn new(links: Option<SharedLinks>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let home = cx.new(Home::new);
        let player = cx.new(|cx| Player::new(window, cx));
        let sheet = cx.new(|_| Sheet::new());
        let subscriptions = [
            cx.subscribe_in(&home, window, |this, _, event: &HomeEvent, window, cx| match event {
                HomeEvent::Open(video) => this.play(video.clone(), 0.0, window, cx),
                HomeEvent::Menu(video) => this.offer(video, cx),
                HomeEvent::Search => this.say("Search isn't here yet. Share a video to FerrisTube to play it.", cx),
            }),
            cx.subscribe(&player, |_, _, _: &PlayerEvent, cx| cx.notify()),
            cx.observe(&sheet, |_, _, cx| cx.notify()),
            cx.observe_window_appearance(window, |_, window, cx| {
                cx.set_global(Theme::chosen(Appearance::Device, window.appearance(), cx));
                cx.refresh_windows();
            }),
        ];
        let links = links.map(|mut links| {
            cx.spawn_in(window, async move |this, cx| {
                while let Some(link) = links.next().await {
                    if this.update_in(cx, |this, window, cx| this.open_link(&link, window, cx)).is_err() {
                        return;
                    }
                }
            })
        });
        Self {
            tab: Tab::default(),
            home,
            player,
            sheet,
            notice: cx.new(|_| Notice::new()),
            images: cx.new(|_| RecentImages::default()),
            back: None,
            _links: links,
            _subscriptions: subscriptions,
        }
    }

    fn play(&mut self, video: Rc<Video>, start: f64, window: &Window, cx: &mut Context<Self>) {
        self.player.update(cx, |player, cx| player.open(video, start, window, cx));
    }

    fn say(&self, text: impl Into<SharedString>, cx: &mut Context<Self>) {
        self.notice.update(cx, |notice, cx| notice.say(text, cx));
    }

    // From another app, which often has words around the link.
    pub fn open_link(&mut self, text: &str, window: &Window, cx: &mut Context<Self>) {
        let (id, start) = match text.split_whitespace().find_map(page_link) {
            Some(PageLink::Video { id, start, .. }) => (id, start),
            Some(PageLink::Short(id)) => (id, 0.0),
            _ => return self.say("FerrisTube can't open this on a phone yet.", cx),
        };
        self.play(Rc::new(Video::with_id(id)), start, window, cx);
    }

    fn open_tab(&mut self, tab: Tab, cx: &mut Context<Self>) {
        if tab == self.tab && tab == Tab::Home {
            self.home.update(cx, Home::go_up);
        }
        self.tab = tab;
        cx.notify();
    }

    fn offer(&mut self, video: &Rc<Video>, cx: &mut Context<Self>) {
        let this = cx.weak_entity();
        let entry = |icon, name: &'static str, act: fn(&Video, &mut App) -> Result<()>, trouble: &'static str| {
            let (video, this) = (video.clone(), this.clone());
            let act = move |_: &mut Window, cx: &mut App| {
                if let Err(error) = act(&video, cx) {
                    log::warn!("{name}: {error:#}");
                    let _ = this.update(cx, |this, cx| this.say(trouble, cx));
                }
            };
            Entry { icon, name: name.into(), act: Rc::new(act) }
        };
        let mut entries = Vec::with_capacity(3);
        if CAN_SHARE {
            entries.push(entry(Icon::Share, "Share", share_video, "The video couldn't be shared."));
        }
        entries.push(entry(Icon::Copy, "Copy link", copy_link, "The link couldn't be copied."));
        entries.push(entry(Icon::External, "Open in browser", open_outside, "There's no browser to open it in."));
        self.sheet.update(cx, |sheet, cx| sheet.open(entries, cx));
    }

    fn way_back(&self, cx: &App) -> Option<Back> {
        if self.sheet.read(cx).is_open() {
            Some(Back::Sheet)
        } else if self.player.read(cx).is_whole() {
            Some(Back::Player)
        } else {
            (self.tab != Tab::Home).then_some(Back::Tab)
        }
    }

    fn on_back(&mut self, event: &BackGestureEvent, _: &mut Window, cx: &mut Context<Self>) {
        if event.phase == BackGesturePhase::Started {
            self.back = self.way_back(cx);
        }
        let Some(back) = self.back else { return };
        let (share, is_over) = match event.phase {
            BackGesturePhase::Started => return,
            BackGesturePhase::Progressed => (event.progress, false),
            BackGesturePhase::Committed => (1.0, true),
            BackGesturePhase::Cancelled => (0.0, true),
        };
        let leaves = is_over && share > 0.0;
        match back {
            Back::Sheet if leaves => self.sheet.update(cx, Sheet::close),
            Back::Sheet => self.sheet.update(cx, |sheet, cx| sheet.lean(share, cx)),
            Back::Player if leaves => self.player.update(cx, Player::shrink),
            Back::Player if is_over => self.player.update(cx, Player::grow),
            Back::Player => self.player.update(cx, |player, cx| player.lean(share * LEANS, cx)),
            Back::Tab if leaves => self.open_tab(Tab::Home, cx),
            Back::Tab => {}
        }
        if is_over {
            self.back = None;
        }
        cx.notify();
    }

    fn render_page(&self, cx: &Context<Self>) -> AnyElement {
        let theme = cx.global::<Theme>();
        let text = match self.tab {
            // It stays as it was drawn while something else moves.
            Tab::Home => return self.home.clone().cached(StyleRefinement::default().size_full()).into_any_element(),
            Tab::Shorts => "Shorts isn't here yet",
            Tab::Subscriptions => "Your subscriptions aren't here yet",
            Tab::You => "Signing in isn't here yet",
        };
        message(Some(self.tab.icon(false)), text.into(), None, theme).into_any_element()
    }
}

fn share_video(video: &Video, _: &mut App) -> Result<()> {
    share(Some(&video.title), &video.address())
}

fn copy_link(video: &Video, cx: &mut App) -> Result<()> {
    cx.write_to_clipboard(ClipboardItem::new_string(video.address()));
    Ok(())
}

fn open_outside(video: &Video, _: &mut App) -> Result<()> {
    Registry::SYSTEM.open(&Url::parse(&video.address())?, None)
}

impl Render for Shell {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // Otherwise the system leaves the app.
        window.set_back_enabled(self.way_back(cx).is_some());
        let theme = cx.global::<Theme>().clone();
        let safe = window.insets().safe_area;
        let tabs = cx.weak_entity();
        div()
            .relative()
            .size_full()
            .image_cache(self.images.clone())
            .font_family(theme.font.clone())
            .text_size(px(14.0))
            .bg(theme.background)
            .text_color(theme.text)
            .child(
                div().absolute().top_0().left_0().right_0().bottom(safe.bottom + px(TABS)).child(self.render_page(cx)),
            )
            .child(div().absolute().bottom_0().left_0().w_full().child(tab_bar(
                self.tab,
                safe.bottom,
                &theme,
                move |tab, _, cx| {
                    let _ = tabs.update(cx, |this, cx| this.open_tab(tab, cx));
                },
            )))
            .child(self.player.clone())
            .child(self.notice.clone())
            .child(self.sheet.clone())
            // Above everything, since the page under the finger has to stay in place during the whole gesture.
            .child(div().id("back").absolute().inset_0().on_back_gesture(cx.listener(Self::on_back)))
    }
}

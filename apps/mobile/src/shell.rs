use std::rc::Rc;

use anyhow::Result;
use ferristube_innertube::{PageLink, page_link};
use ferristube_links_sys::{CAN_SHARE, Registry, share};
use ferristube_ui::icons::Icon;
use ferristube_ui::images::RecentImages;
use ferristube_ui::theme::{Appearance, Theme};
use ferristube_ui::{CreateLink, create_links};
use futures::StreamExt;
use gpui::prelude::*;
use gpui::{
    AnyElement, App, BackGestureEvent, BackGesturePhase, ClipboardItem, Context, Entity, SharedString, StyleRefinement,
    Subscription, Task, Window, div, px,
};
use url::Url;

use crate::SharedLinks;
use crate::account::Deed;
use crate::home::{Home, HomeEvent};
use crate::notice::Notice;
use crate::player::{Player, PlayerEvent};
use crate::sheet::{Entry, Menu, Sheet};
use crate::soon::message;
use crate::tabs::{Marks, TABS, Tab, tab_bar};
use crate::video::Video;

// How far a page follows the back gesture before the finger lets go.
const LEANS: f32 = 0.35;

// The tabs and their pages, with the video over them.
pub struct Shell {
    tab: Tab,
    marks: Marks,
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
    Panel,
    FullScreen,
    Player,
    Tab,
}

impl Shell {
    pub fn new(links: Option<SharedLinks>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let home = cx.new(Home::new);
        let player = cx.new(|cx| Player::new(window, cx));
        let sheet = cx.new(|_| Sheet::new());
        let subscriptions = [
            cx.subscribe_in(&home, window, |this, _, event: &HomeEvent, _, cx| match event {
                HomeEvent::Open(video) => this.play(video.clone(), 0.0, cx),
                HomeEvent::Menu(video) => this.offer(video, cx),
                HomeEvent::Search => this.say("Search isn't here yet. Share a video to FerrisTube to play it.", cx),
            }),
            cx.subscribe(&player, |this, _, event: &PlayerEvent, cx| match event {
                PlayerEvent::Moved => cx.notify(),
                PlayerEvent::Say(text) => this.say(text.clone(), cx),
                PlayerEvent::Menu(menu) => this.sheet.update(cx, |sheet, cx| sheet.open(menu.clone(), cx)),
                PlayerEvent::Needs(deed) => this.ask_to_sign_in(*deed, cx),
            }),
            cx.observe(&sheet, |_, _, cx| cx.notify()),
            cx.observe_window_appearance(window, |_, window, cx| {
                cx.set_global(Theme::chosen(Appearance::Device, window.appearance(), cx));
                cx.refresh_windows();
            }),
        ];
        let links = links.map(|mut links| {
            cx.spawn_in(window, async move |this, cx| {
                while let Some(link) = links.next().await {
                    if this.update(cx, |this, cx| this.open_link(&link, cx)).is_err() {
                        return;
                    }
                }
            })
        });
        Self {
            tab: Tab::default(),
            marks: Marks::default(),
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

    fn play(&mut self, video: Rc<Video>, start: f64, cx: &mut Context<Self>) {
        self.player.update(cx, |player, cx| player.open(video, start, cx));
    }

    // Signing in begins here, wherever in the app someone needs it.
    fn ask_to_sign_in(&self, deed: Deed, cx: &mut Context<Self>) {
        self.say(deed.answer(), cx);
    }

    fn say(&self, text: impl Into<SharedString>, cx: &mut Context<Self>) {
        self.notice.update(cx, |notice, cx| notice.say(text, cx));
    }

    // From another app, which often has words around the link.
    pub fn open_link(&mut self, text: &str, cx: &mut Context<Self>) {
        let (id, start) = match text.split_whitespace().find_map(page_link) {
            Some(PageLink::Video { id, start, .. }) => (id, start),
            Some(PageLink::Short(id)) => (id, 0.0),
            _ => return self.say("FerrisTube can't open this on a phone yet.", cx),
        };
        self.play(Rc::new(Video::with_id(id)), start, cx);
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
            Entry::new(icon, name, Rc::new(act))
        };
        let mut entries = Vec::with_capacity(3);
        if CAN_SHARE {
            entries.push(entry(Icon::Share, "Share", share_video, "The video couldn't be shared."));
        }
        entries.push(entry(Icon::Copy, "Copy link", copy_link, "The link couldn't be copied."));
        entries.push(entry(Icon::External, "Open in browser", open_outside, "There's no browser to open it in."));
        self.sheet.update(cx, |sheet, cx| sheet.open(Menu { entries, ..Menu::default() }, cx));
    }

    // YouTube only lets people do these on its website.
    fn offer_to_create(&mut self, cx: &mut Context<Self>) {
        // A post needs the person's channel.
        let entries = create_links(None).map(|CreateLink { icon, label, url }| {
            let this = cx.weak_entity();
            let open = move |_: &mut Window, cx: &mut App| {
                let opened = Url::parse(&url).map_err(Into::into).and_then(|url| Registry::SYSTEM.open(&url, None));
                if let Err(error) = opened {
                    log::warn!("{label}: {error:#}");
                    let _ = this.update(cx, |this, cx| this.say("There's no browser to open it in.", cx));
                }
            };
            Entry::new(icon, label, Rc::new(open)).set_to("On the website")
        });
        let menu = Menu { title: Some("Create".into()), entries: entries.collect(), ..Menu::default() };
        self.sheet.update(cx, |sheet, cx| sheet.open(menu, cx));
    }

    fn way_back(&self, cx: &App) -> Option<Back> {
        if self.sheet.read(cx).is_open() {
            Some(Back::Sheet)
        } else if self.player.read(cx).is_full() {
            Some(Back::FullScreen)
        } else if self.player.read(cx).is_whole() {
            let has_panel = self.player.read(cx).watch().read(cx).has_panel();
            Some(if has_panel { Back::Panel } else { Back::Player })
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
            Back::Panel => {
                let watch = self.player.read(cx).watch().clone();
                watch.update(cx, |watch, cx| if leaves { watch.go_back(cx) } else { watch.lean_panel(share, cx) });
            }
            Back::FullScreen if leaves => self.player.update(cx, |player, cx| player.set_full(false, cx)),
            Back::FullScreen => {}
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
        let (tabs, creator) = (cx.weak_entity(), cx.weak_entity());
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
                &self.marks,
                safe.bottom,
                &theme,
                move |tab, _, cx| {
                    let _ = tabs.update(cx, |this, cx| this.open_tab(tab, cx));
                },
                move |_, cx| {
                    let _ = creator.update(cx, |this, cx| this.offer_to_create(cx));
                },
            )))
            .child(self.player.clone())
            .child(self.notice.clone())
            .child(self.sheet.clone())
            // Above everything, since the page under the finger has to stay in place during the whole gesture.
            .child(div().id("back").absolute().inset_0().on_back_gesture(cx.listener(Self::on_back)))
    }
}

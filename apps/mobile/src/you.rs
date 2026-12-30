use std::rc::Rc;

use ferristube_backend::Backend;
use ferristube_backend::accounts::{Accounts, Entry};
use ferristube_innertube::{Card, FeedKind, Message, Section};
use ferristube_ui::icons::Icon;
use ferristube_ui::theme::Theme;
use gpui::prelude::*;
use gpui::{
    AnyElement, App, ClickEvent, Context, Div, Entity, EventEmitter, FontWeight, Role, ScrollHandle, SharedString,
    Stateful, Subscription, Task, Window, div, px,
};

use crate::downloads::DownloadList;
use crate::list_page::Listing;
use crate::small_row::{small_card, waiting_small_row};
use crate::soon::{message, wide_button};
use crate::top_bar::{TOP_BAR, icon_button};
use crate::video::Video;
use crate::video_row::avatar;

const PICTURE: f32 = 72.0;
const HEADING: f32 = 48.0;
const DOWNLOADS: f32 = 52.0;
const LAST_SPACE: f32 = 140.0;

pub enum YouEvent {
    Open(Rc<Video>),
    Go(Listing),
    SignIn,
    // On one of the person's computers.
    SignInThere,
    Switch,
    SignOut,
    Settings,
    Downloads,
}

// Who is signed in, and the start of each of their lists.
pub struct You {
    backend: Backend,
    accounts: Entity<Accounts>,
    lists: Lists,
    scroll: ScrollHandle,
    load: Option<Task<()>>,
    _accounts: Subscription,
    // How many there are, or how many are on their way.
    downloads: SharedString,
    _downloads: Subscription,
}

enum Lists {
    Waiting,
    Shown(Vec<Shelf>),
    Empty(Option<Message>),
    Failed,
}

struct Shelf {
    title: SharedString,
    all: Option<Listing>,
    cards: Vec<(Rc<Video>, Option<Listing>)>,
    scroll: ScrollHandle,
}

impl Shelf {
    fn read(section: Section) -> Self {
        let title: SharedString = section.title.unwrap_or_default().into();
        let cards = section.cards.into_iter().filter_map(|card| match card {
            Card::Video(video) => Some((Rc::new(video.into()), None)),
            Card::Playlist(playlist) => {
                let listing = Listing::Playlist { id: playlist.id.clone(), title: playlist.title.clone().into() };
                Some((Rc::new(playlist.into()), Some(listing)))
            }
            _ => None,
        });
        let cards = cards.collect();
        let all = section.more.and_then(|more| Listing::of(&more.page, title.clone()));
        Self { title, all, cards, scroll: ScrollHandle::new() }
    }
}

impl EventEmitter<YouEvent> for You {}

impl You {
    pub fn new(accounts: Entity<Accounts>, cx: &mut Context<Self>) -> Self {
        Self {
            backend: cx.global::<Backend>().clone(),
            lists: Lists::Waiting,
            scroll: ScrollHandle::new(),
            load: None,
            _accounts: cx.observe(&accounts, |_, _, cx| cx.notify()),
            downloads: Self::count_downloads(cx),
            _downloads: cx.observe(&DownloadList::of(cx), |this, _, cx| {
                let now = Self::count_downloads(cx);
                if now != this.downloads {
                    this.downloads = now;
                    cx.notify();
                }
            }),
            accounts,
        }
    }

    // Somebody else is signed in, or nobody.
    pub fn forget(&mut self, cx: &mut Context<Self>) {
        self.lists = Lists::Waiting;
        self.load = None;
        cx.notify();
    }

    // To call when the person comes to the page. What is there stays until the new lists are.
    pub fn load(&mut self, cx: &mut Context<Self>) {
        if self.load.is_some() || !self.backend.youtube.account().is_signed_in() {
            return;
        }
        let youtube = self.backend.youtube.clone();
        let feed = self.backend.run(async move { youtube.feed(FeedKind::You).await });
        self.load = Some(cx.spawn(async move |this, cx| {
            let feed = feed.await;
            let _ = this.update(cx, |this, cx| {
                this.load = None;
                match feed {
                    Ok(feed) if feed.sections.is_empty() => this.lists = Lists::Empty(feed.message),
                    Ok(feed) => this.lists = Lists::Shown(feed.sections.into_iter().map(Shelf::read).collect()),
                    Err(error) => {
                        log::warn!("the person's lists didn't load: {error:#}");
                        if !matches!(this.lists, Lists::Shown(_)) {
                            this.lists = Lists::Failed;
                        }
                    }
                }
                cx.notify();
            });
        }));
    }

    fn render_signed_out(&self, theme: &Theme, cx: &Context<Self>) -> Div {
        let is_busy = self.accounts.read(cx).is_signing_in();
        let button = wide_button("sign-in", if is_busy { "Signing in..." } else { "Sign in" }, theme)
            .when(is_busy, |button| button.opacity(0.5))
            .on_click(cx.listener(|_, _, _, cx| cx.emit(YouEvent::SignIn)));
        let there = pill("sign-in-there", None, "Sign in with your computer", theme)
            .on_click(cx.listener(|_, _, _, cx| cx.emit(YouEvent::SignInThere)));
        let page = message(Some(Icon::Account), "See your subscriptions and playlists".into(), None, theme);
        page.child(button).child(there)
    }

    fn render_person(&self, person: Option<&Entry>, theme: &Theme) -> Div {
        let name = person.map_or_else(|| "YouTube account".into(), |person| person.name.clone());
        let facts = person.into_iter().flat_map(|person| [&person.handle, &person.detail]).flatten();
        let facts: Vec<&str> = facts.map(AsRef::as_ref).collect();
        let name = div().truncate().text_size(px(22.0)).line_height(px(28.0)).font_weight(FontWeight::BOLD).child(name);
        let line = div().truncate().text_size(px(13.0)).line_height(px(18.0)).text_color(theme.text_secondary);
        div()
            .px_3()
            .flex()
            .items_center()
            .gap_3()
            .child(avatar(person.and_then(|person| person.photo.clone()), PICTURE, theme))
            .child(div().flex_1().min_w_0().child(name).child(line.child(SharedString::from(facts.join(" · ")))))
    }

    fn render_shelf(&self, index: usize, shelf: &Shelf, theme: &Theme, cx: &Context<Self>) -> impl IntoElement + use<> {
        let all = shelf.all.clone().map(|listing| {
            pill("view-all", None, "View all", theme)
                .on_click(cx.listener(move |_, _, _, cx| cx.emit(YouEvent::Go(listing.clone()))))
        });
        let title = div().flex_1().min_w_0().truncate().text_size(px(18.0)).font_weight(FontWeight::BOLD);
        let cards = shelf.cards.iter().enumerate().map(|(place, (video, listing))| {
            let (this, listing) = (cx.weak_entity(), listing.clone());
            small_card(
                place,
                video,
                theme,
                move |video, _: &mut Window, cx: &mut App| {
                    let event = listing.clone().map_or_else(|| YouEvent::Open(video.clone()), YouEvent::Go);
                    let _ = this.update(cx, |_, cx| cx.emit(event));
                },
                cx,
            )
        });
        let cards = cards.collect::<Vec<_>>();
        div()
            .id(("shelf", index))
            .pt_4()
            .child(
                div()
                    .h(px(HEADING))
                    .px_3()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(title.child(shelf.title.clone()))
                    .children(all),
            )
            .child(
                div()
                    .id("cards")
                    .w_full()
                    .px_3()
                    .flex()
                    .gap_3()
                    .overflow_x_scroll()
                    .restrict_scroll_to_axis()
                    .track_scroll(&shelf.scroll)
                    .children(cards),
            )
    }

    fn count_downloads(cx: &App) -> SharedString {
        let list = DownloadList::of(cx).read(cx);
        match (list.active(), list.known().snapshot().items.len()) {
            (0, 0) => SharedString::default(),
            (0, count) => count.to_string().into(),
            (active, _) if list.waits_for().is_some() => format!("{active} waiting").into(),
            (active, _) => format!("{active} downloading").into(),
        }
    }

    // There without an account and without a connection too.
    fn render_downloads(&self, theme: &Theme, cx: &Context<Self>) -> Stateful<Div> {
        let pressed = theme.chip;
        div()
            .id("downloads")
            .role(Role::Button)
            .aria_label("Downloads")
            .flex_none()
            .w_full()
            .h(px(DOWNLOADS))
            .px_3()
            .flex()
            .items_center()
            .gap_4()
            .active(move |row| row.bg(pressed))
            .on_click(cx.listener(|_, _, _, cx| cx.emit(YouEvent::Downloads)))
            .child(Icon::Download.view(24.0, theme.text))
            .child(div().flex_1().text_size(px(16.0)).child("Downloads"))
            .child(div().text_size(px(14.0)).text_color(theme.text_secondary).child(self.downloads.clone()))
            .child(Icon::Forward.view(20.0, theme.text_secondary))
    }

    fn render_lists(&self, theme: &Theme, cx: &Context<Self>) -> Vec<AnyElement> {
        let note = |text: SharedString| {
            div().w_full().px_6().pt_8().text_center().text_size(px(14.0)).line_height(px(20.0)).child(text)
        };
        match &self.lists {
            Lists::Waiting => (0..4).map(|_| waiting_small_row(theme).into_any_element()).collect(),
            Lists::Shown(shelves) => {
                let shelves = shelves.iter().enumerate();
                shelves.map(|(index, shelf)| self.render_shelf(index, shelf, theme, cx).into_any_element()).collect()
            }
            Lists::Empty(said) => {
                let text = said.as_ref().and_then(|said| said.text.clone());
                vec![note(text.map_or_else(|| "There's nothing here yet.".into(), Into::into)).into_any_element()]
            }
            Lists::Failed => {
                let again = cx.listener(|this, _: &ClickEvent, _, cx| {
                    this.forget(cx);
                    this.load(cx);
                });
                let button = wide_button("try-again", "Try again", theme).on_click(again);
                let text = note("Your lists didn't load. Check your connection and try again.".into());
                vec![text.into_any_element(), div().pt_4().flex().justify_center().child(button).into_any_element()]
            }
        }
    }
}

fn pill(id: &'static str, icon: Option<Icon>, label: &'static str, theme: &Theme) -> Stateful<Div> {
    let pressed = theme.chip_hover;
    div()
        .id(id)
        .role(Role::Button)
        .aria_label(label)
        .flex_none()
        .h(px(32.0))
        .px_3()
        .flex()
        .items_center()
        .gap(px(6.0))
        .rounded_full()
        .bg(theme.chip)
        .text_size(px(13.0))
        .font_weight(FontWeight::MEDIUM)
        .active(move |pill| pill.bg(pressed))
        .children(icon.map(|icon| icon.view(18.0, theme.text)))
        .child(label)
}

impl Render for You {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let safe = window.insets().safe_area;
        let theme = cx.global::<Theme>().clone();
        let page = div().size_full().flex().flex_col().pt(safe.top).pl(safe.left).pr(safe.right).bg(theme.background);
        let gear = icon_button("settings", Icon::SettingsOutline, "Settings", 24.0, &theme)
            .on_click(cx.listener(|_, _, _, cx| cx.emit(YouEvent::Settings)));
        let gear = div().flex_none().w_full().h(px(TOP_BAR)).flex().justify_end().child(gear);
        let accounts = self.accounts.read(cx);
        if !accounts.is_signed_in() {
            let page = page.child(gear).child(self.render_downloads(&theme, cx));
            return page.child(div().flex_1().w_full().child(self.render_signed_out(&theme, cx)));
        }
        let switch = pill("switch", Some(Icon::SwitchAccount), "Switch account", &theme)
            .on_click(cx.listener(|_, _, _, cx| cx.emit(YouEvent::Switch)));
        let sign_out = pill("sign-out", Some(Icon::SignOut), "Sign out", &theme)
            .on_click(cx.listener(|_, _, _, cx| cx.emit(YouEvent::SignOut)));
        page.child(gear).child(
            div()
                .id("you")
                .flex_1()
                .min_h_0()
                .w_full()
                .overflow_y_scroll()
                .restrict_scroll_to_axis()
                .track_scroll(&self.scroll)
                .child(self.render_person(accounts.current(), &theme))
                .child(div().px_3().pt_4().flex().gap_2().child(switch).child(sign_out))
                .child(div().pt_4().child(self.render_downloads(&theme, cx)))
                .children(self.render_lists(&theme, cx))
                .child(div().h(px(LAST_SPACE))),
        )
    }
}

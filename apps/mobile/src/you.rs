use std::rc::Rc;

use ferristube_backend::accounts::{Accounts, Entry};
use ferristube_backend::{Backend, KnownWords, Word, unless_offline, word};
use ferristube_innertube::{Card, FeedKind, Message, Section};
use ferristube_text as text;
use ferristube_ui::icons::Icon;
use ferristube_ui::theme::{BRAND, Theme};
use gpui::prelude::*;
use gpui::{
    AnyElement, App, ClickEvent, Context, Div, Entity, EventEmitter, FontWeight, Role, ScrollHandle, SharedString,
    Stateful, Subscription, Task, Window, div, img, linear_color_stop, linear_gradient, px, rgb,
};
use log::Level;

use crate::downloads::DownloadList;
use crate::letters::{Grows, are_large};
use crate::list_page::Listing;
use crate::press::Touchable;
use crate::small_row::{small_card, waiting_small_row};
use crate::soon::{message, wide_button};
use crate::tabs::{DOT, bar_height};
use crate::tone::{Tone, is_light, on_tone};
use crate::top_bar::{TOP_BAR, icon_button};
use crate::updates::Updates;
use crate::video::Video;
use crate::video_row::avatar_of;
use crate::wide::page_insets;

const PICTURE: f32 = 100.0;
const NAME: (f32, f32) = (26.0, 32.0);
const HEADING: f32 = 48.0;
const DOWNLOADS: f32 = 52.0;
const LAST_SPACE: f32 = 140.0;
// By eye from YouTube's own drawing: how far down the tint of the person's picture goes.
const GLOWS: f32 = 330.0;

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
    // Of the person's picture.
    tone: Option<Tone>,
    // What the gear is called while a new version is out.
    update_label: Option<SharedString>,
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
        cx.observe(&Updates::of(cx), |_, _, cx| cx.notify()).detach();
        cx.observe_global::<KnownWords>(|this, cx| {
            this.update_label = None;
            this.downloads = Self::count_downloads(cx);
            cx.notify();
        })
        .detach();
        Self {
            backend: cx.global::<Backend>().clone(),
            lists: Lists::Waiting,
            tone: None,
            update_label: None,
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
        self.tone = None;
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
                        log::log!(unless_offline(&error, Level::Warn), "the person's lists didn't load: {error:#}");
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
        let button = wide_button(
            "sign-in",
            if is_busy { text::account::SIGNING_IN.get().into() } else { word(Word::SignIn, cx) },
            theme,
        )
        .when(is_busy, |button| button.opacity(0.5))
        .on_click(cx.listener(|_, _, _, cx| cx.emit(YouEvent::SignIn)));
        let there = pill("sign-in-there", None, text::account::SIGN_IN_WITH_COMPUTER.get(), theme)
            .on_click(cx.listener(|_, _, _, cx| cx.emit(YouEvent::SignInThere)));
        let page = message(Some(Icon::Account), text::account::SHOW_MORE.get().into(), None, theme);
        page.child(button).child(there)
    }

    fn tint(&mut self, tone: Option<Tone>, cx: &mut Context<Self>) {
        self.tone = tone;
        cx.notify();
    }

    fn render_person(&self, person: Option<&Entry>, theme: &Theme, cx: &Context<Self>) -> Div {
        let photo = person.and_then(|person| person.photo.clone());
        let photo = photo.map(|photo| img(photo).on_image(on_tone(self.tone, Self::tint, cx)));
        let known = person.map_or_else(|| text::account::DEFAULT_NAME.get().into(), |person| person.name.clone());
        let facts = person.into_iter().flat_map(|person| [&person.handle, &person.detail]).flatten();
        let facts: Vec<&str> = facts.map(AsRef::as_ref).collect();
        let name = div().line_clamp(2).text_ellipsis().text_size(px(NAME.0)).line_height(px(NAME.1));
        let line = div().text_size(px(12.0)).line_height(px(18.0));
        let line = if are_large() { line } else { line.truncate() };
        let line = line.text_color(theme.text_secondary);
        div().px_3().flex().items_center().gap_4().child(avatar_of(photo, PICTURE, theme)).child(
            div()
                .flex_1()
                .min_w_0()
                .child(name.font_weight(FontWeight::BOLD).child(known))
                .child(line.child(SharedString::from(facts.join(" · ")))),
        )
    }

    fn render_shelf(&self, index: usize, shelf: &Shelf, theme: &Theme, cx: &Context<Self>) -> impl IntoElement + use<> {
        let all = shelf.all.clone().map(|listing| {
            way("view-all", text::lists::VIEW_ALL.get(), theme)
                .on_click(cx.listener(move |_, _, _, cx| cx.emit(YouEvent::Go(listing.clone()))))
        });
        let title = div().flex_1().min_w_0().truncate().text_size(px(20.0)).font_weight(FontWeight::BOLD);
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
                    .tall(HEADING)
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
            (active, _) if list.waits_for().is_some() => text::lists::downloads_waiting(active).into(),
            (active, _) => text::lists::downloads_running(active).into(),
        }
    }

    // There without an account and without a connection too.
    fn render_downloads(&self, theme: &Theme, cx: &Context<Self>) -> Stateful<Div> {
        div()
            .id("downloads")
            .role(Role::Button)
            .aria_label(text::lists::TO_DOWNLOADS.get())
            .flex_none()
            .w_full()
            .tall(DOWNLOADS)
            .px_3()
            .flex()
            .items_center()
            .gap_4()
            .ripples(theme)
            .on_click(cx.listener(|_, _, _, cx| cx.emit(YouEvent::Downloads)))
            .child(Icon::Download.view(24.0, theme.text))
            .child(div().flex_1().text_size(px(16.0)).child(text::lists::TO_DOWNLOADS.get()))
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
                vec![note(text.map_or_else(|| text::lists::YOURS_EMPTY.get().into(), Into::into)).into_any_element()]
            }
            Lists::Failed => {
                let again = cx.listener(|this, _: &ClickEvent, _, cx| {
                    this.forget(cx);
                    this.load(cx);
                });
                let button = wide_button("try-again", text::common::TRY_AGAIN.get(), theme).on_click(again);
                let text = note(text::lists::YOURS_NOT_LOADED.get().into());
                vec![text.into_any_element(), div().pt_4().flex().justify_center().child(button).into_any_element()]
            }
        }
    }
}

// One that leads somewhere, without a shape of its own.
fn way(id: &'static str, label: &'static str, theme: &Theme) -> Stateful<Div> {
    div()
        .id(id)
        .role(Role::Button)
        .aria_label(label)
        .flex_none()
        .tall(48.0)
        .px_2()
        .flex()
        .items_center()
        .rounded_full()
        .text_size(px(14.0))
        .text_color(theme.link)
        .lights_up(theme)
        .child(label)
}

fn pill(id: &'static str, icon: Option<Icon>, label: &'static str, theme: &Theme) -> Stateful<Div> {
    div()
        .id(id)
        .role(Role::Button)
        .aria_label(label)
        .flex_none()
        .tall(32.0)
        .px_3()
        .flex()
        .items_center()
        .gap(px(6.0))
        .rounded_full()
        .bg(theme.chip)
        .text_size(px(12.0))
        .font_weight(FontWeight::MEDIUM)
        .lights_up(theme)
        .children(icon.map(|icon| icon.view(18.0, theme.text)))
        .child(label)
}

impl Render for You {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let safe = page_insets(window);
        let theme = cx.global::<Theme>().clone();
        let page = div().size_full().flex().flex_col().pt(safe.top).pl(safe.left).pr(safe.right).bg(theme.background);
        let has_update = Updates::of(cx).read(cx).has_news();
        let dot = || div().absolute().top(px(12.0)).right(px(12.0)).size(px(DOT)).rounded_full().bg(rgb(BRAND));
        let settings = word(Word::Settings, cx);
        let update_label = has_update
            .then(|| self.update_label.get_or_insert_with(|| text::phone::update_waits(&settings).into()).clone());
        let gear = icon_button("settings", Icon::SettingsOutline, settings, 24.0, &theme)
            .when_some(update_label, |gear, label| gear.relative().aria_label(label).child(dot()))
            .on_click(cx.listener(|_, _, _, cx| cx.emit(YouEvent::Settings)));
        let top = div().flex_none().w_full().h(px(TOP_BAR)).flex().items_center().justify_between();
        let accounts = self.accounts.read(cx);
        let gear = if accounts.is_signed_in() {
            let accounts =
                pill("switch", None, text::account::LIST.get(), &theme).child(Icon::ExpandMore.view(18.0, theme.text));
            top.pl_3().child(accounts.on_click(cx.listener(|_, _, _, cx| cx.emit(YouEvent::Switch)))).child(gear)
        } else {
            top.child(div()).child(gear)
        };
        if !accounts.is_signed_in() {
            let page = page.child(gear).child(self.render_downloads(&theme, cx));
            return page
                .child(div().flex_1().w_full().pb(bar_height(window)).child(self.render_signed_out(&theme, cx)));
        }
        let has_photo = accounts.current().is_some_and(|person| person.photo.is_some());
        let glow = self.tone.filter(|_| has_photo).map(|tone| {
            let color = if is_light(&theme) { tone.at(0.88, 0.5) } else { tone.at(0.16, 0.5) };
            let (from, to) = (linear_color_stop(color, 0.0), linear_color_stop(color.opacity(0.0), 1.0));
            div().absolute().top_0().left_0().w_full().h(px(GLOWS)).bg(linear_gradient(180.0, from, to))
        });
        let page = page.relative().children(glow);
        let sign_out = pill("sign-out", Some(Icon::SignOut), text::account::SIGN_OUT.get(), &theme)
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
                .child(self.render_person(accounts.current(), &theme, cx))
                .child(div().px_3().pt_4().flex().gap_2().child(sign_out))
                .child(div().pt_4().child(self.render_downloads(&theme, cx)))
                .children(self.render_lists(&theme, cx))
                .child(div().h(px(LAST_SPACE) + bar_height(window))),
        )
    }
}

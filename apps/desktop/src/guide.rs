use std::time::Duration;

use ferristube_backend::{KnownWords, Word, word};
use ferristube_innertube::{FeedKind, Subscription};
use ferristube_streamer::Cover;
use ferristube_tidy::{Part, Parts};
use gpui::prelude::*;
use gpui::{
    AnyElement, App, ClickEvent, Context, Div, Entity, EventEmitter, FontWeight, ImageSource, ListAlignment, ListState,
    MouseButton, MouseDownEvent, Pixels, Point, SharedString, Stateful, Subscription as KeyListener, Task, Window, div,
    img, list, px, rgb, transparent_black,
};
use log::Level;

use crate::backend::{Backend, unless_offline};
use crate::browser::open_in_browser;
use crate::buttons::outlined;
use crate::context_menu::ContextMenu;
use crate::extensions::Extensions;
use crate::form::reachable;
use crate::guide_explore::{ExploreEntry, ExploreGroup, ExploreTarget};
use crate::icons::Icon;
use crate::library::Subscriptions;
use crate::motion::{Entrance, Look, Presence};
use crate::navigation::{PageEvent, Place};
use crate::page_menu::{MenuEntry, PageMenu};
use crate::settings::Settings;
use crate::streamer::{Streamer, covers};
use crate::theme::{BRAND, Theme, black};
use crate::top_bar::is_at_guide_button;
use crate::watch_page::TOP_BAR;

const FULL: f32 = 240.0;
const SMALL: f32 = 72.0;
// Where the website changes the guide's size.
const FULL_FROM: f32 = 1313.0;
const SMALL_FROM: f32 = 792.0;
const ROW: f32 = 40.0;
const ROW_WIDTH: f32 = 204.0;
const ROW_GAP: f32 = 2.0;
// The border is always there, so that a row doesn't move when it's opened.
const ROW_PADDING: f32 = 11.0;
const FOOTER: f32 = 72.0;
const OVERDRAW: f32 = 200.0;
// More than this are behind "Show more".
const FIRST_CHANNELS: usize = 7;
const SETTLE: Duration = Duration::from_secs(1);

const HOW_IT_WORKS: &str = "https://www.youtube.com/howyoutubeworks/";
const TERMS: &str = "https://www.youtube.com/t/terms";
const PRIVACY: &str = "https://policies.google.com/privacy";
const MORE_LINKS: [(&str, &str); 7] = [
    ("About", "https://about.youtube/"),
    ("Press", "https://about.youtube/press/"),
    ("Copyright", "https://www.youtube.com/about/copyright/"),
    ("Contact us", "https://www.youtube.com/t/contact_us/"),
    ("Creators", "https://www.youtube.com/creators/"),
    ("Advertise", "https://www.youtube.com/ads/"),
    ("Developers", "https://developers.google.com/youtube"),
];

pub struct Guide {
    backend: Backend,
    place: Place,
    small: Vec<Entry>,
    rows: Vec<Row>,
    list: ListState,
    channels: Vec<Channel>,
    explore: Vec<ExploreGroup>,
    is_expanded: bool,
    // Whether what is behind "More" is there.
    is_unfolded: bool,
    more_links: Entity<PageMenu>,
    has_failed: bool,
    load: Option<Task<()>>,
    // Closes the drawer with Escape. Only there while it's open.
    drawer: Option<KeyListener>,
    drawer_look: Presence,
    // Of what is beside the page, which changes its size at once.
    entrance: Entrance,
    hidden: Parts,
    // Streamer mode folds the channels away.
    is_folded: bool,
    _subscriptions: [KeyListener; 4],
}

struct Entry {
    icon: Icon,
    selected_icon: Icon,
    label: SharedString,
    place: Place,
}

struct Channel {
    id: SharedString,
    name: SharedString,
    avatar: Option<ImageSource>,
    is_live: bool,
    has_new: bool,
}

enum Row {
    Entry(Entry),
    Header(SharedString),
    You,
    Line,
    Channel(usize),
    ShowMore,
    ShowLess,
    Uncover,
    More,
    SignIn,
    // By its place in `Guide::explore`.
    ExploreTitle(usize),
    Explore(usize, usize),
}

impl EventEmitter<PageEvent> for Guide {}

impl Guide {
    pub fn new(cx: &mut Context<Self>) -> Self {
        let mut this = Self {
            backend: cx.global::<Backend>().clone(),
            place: Place::HOME,
            small: Vec::new(),
            rows: Vec::new(),
            list: ListState::new(0, ListAlignment::Top, px(OVERDRAW)),
            channels: Vec::new(),
            explore: Vec::new(),
            is_expanded: false,
            is_unfolded: false,
            more_links: cx.new(PageMenu::new),
            has_failed: false,
            load: None,
            drawer: None,
            drawer_look: Presence::panel(),
            entrance: Entrance::default(),
            hidden: cx.global::<Extensions>().tidy().parts(),
            is_folded: covers(Cover::Subscriptions, cx),
            _subscriptions: [
                cx.observe_global::<Extensions>(|this, cx| {
                    let hidden = cx.global::<Extensions>().tidy().parts();
                    if this.hidden != hidden {
                        this.hidden = hidden;
                        this.arrange(cx);
                        cx.notify();
                    }
                }),
                cx.observe_global::<KnownWords>(|this, cx| {
                    this.arrange(cx);
                    cx.notify();
                }),
                cx.observe_global::<Streamer>(|this, cx| this.fold(covers(Cover::Subscriptions, cx), cx)),
                Subscriptions::follow(cx, |this, _, cx| this.load_soon(cx)),
            ],
        };
        this.reload(cx);
        this
    }

    pub fn set_place(&mut self, place: Place, cx: &mut Context<Self>) {
        if self.place != place {
            self.fold(covers(Cover::Subscriptions, cx), cx);
        }
        if self.place.has_player() && !place.has_player() {
            self.entrance = Entrance::now();
        }
        self.place = place;
        self.shut_drawer();
        if self.has_failed {
            self.load(cx);
        }
        cx.notify();
    }

    // For when someone else is signed in, or nobody.
    pub fn reload(&mut self, cx: &mut Context<Self>) {
        self.channels.clear();
        self.explore.clear();
        self.is_expanded = false;
        self.has_failed = false;
        self.load = None;
        if self.is_signed_in() || self.is_unfolded {
            self.load(cx);
        }
        self.arrange(cx);
        cx.notify();
    }

    // For when YouTube answers in another language. Its guide also has words for someone without an account.
    pub fn follow_language(&mut self, cx: &mut Context<Self>) {
        self.reload(cx);
        if self.load.is_none() {
            self.load(cx);
        }
    }

    // Opens or closes the guide, as a drawer over the page where there is no room beside it.
    pub fn toggle(&mut self, window: &Window, cx: &mut Context<Self>) {
        if has_room(window) && self.is_beside() {
            let settings = cx.global_mut::<Settings>();
            settings.guide_open = !settings.guide_open;
            self.entrance = Entrance::now();
            cx.global::<Settings>().save(cx);
        } else if self.drawer.is_some() {
            self.shut_drawer();
        } else {
            self.drawer_look.set(true);
            let guide = cx.weak_entity();
            self.drawer = Some(cx.intercept_keystrokes(move |event, _, cx| {
                if event.keystroke.key == "escape" {
                    let _ = guide.update(cx, |guide, cx| guide.close_drawer(cx));
                    cx.stop_propagation();
                }
            }));
        }
        cx.notify();
    }

    fn close_drawer(&mut self, cx: &mut Context<Self>) {
        self.shut_drawer();
        cx.notify();
    }

    fn shut_drawer(&mut self) {
        self.drawer = None;
        self.drawer_look.set(false);
    }

    fn is_beside(&self) -> bool {
        !self.place.has_player()
    }

    fn is_at(&self, entry: &Entry) -> bool {
        match (&self.place, &entry.place) {
            (Place::Short(_), Place::Short(_)) => true,
            (place, entry) => place == entry,
        }
    }

    fn is_signed_in(&self) -> bool {
        self.backend.youtube.account().is_signed_in()
    }

    // After someone subscribed to a channel or left one. Several of them can follow each other quickly.
    fn load_soon(&mut self, cx: &Context<Self>) {
        self.load = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(SETTLE).await;
            let _ = this.update(cx, |this, cx| this.load(cx));
        }));
    }

    fn load(&mut self, cx: &Context<Self>) {
        let youtube = self.backend.youtube.clone();
        let guide = self.backend.run(async move { youtube.guide().await });
        self.has_failed = false;
        self.load = Some(cx.spawn(async move |this, cx| {
            let guide = guide.await;
            let _ = this.update(cx, |this, cx| {
                match guide {
                    Ok(guide) => {
                        this.channels = guide.subscriptions.into_iter().map(Into::into).collect();
                        let is_signed_in = this.is_signed_in();
                        let groups = guide.sections.into_iter();
                        this.explore = groups.filter_map(|group| ExploreGroup::read(group, is_signed_in)).collect();
                        this.arrange(cx);
                    }
                    Err(error) => {
                        log::log!(unless_offline(&error, Level::Error), "the guide didn't load: {error:#}");
                        this.has_failed = true;
                    }
                }
                cx.notify();
            });
        }));
    }

    fn arrange(&mut self, cx: &App) {
        let home = || Entry::new(Icon::Home, Icon::HomeFilled, word(Word::Home, cx), Place::HOME);
        let shorts = || Entry::new(Icon::Shorts, Icon::ShortsFilled, word(Word::Shorts, cx), Place::Short(None));
        let subscriptions = || {
            let place = Place::Feed(FeedKind::Subscriptions);
            Entry::new(Icon::Subscriptions, Icon::SubscriptionsFilled, word(Word::Subscriptions, cx), place)
        };
        let history = || {
            let place = Place::Feed(FeedKind::History);
            Entry::new(Icon::History, Icon::History, word(Word::History, cx), place)
        };
        let playlists = || {
            let place = Place::Feed(FeedKind::Playlists);
            Entry::new(Icon::Playlist, Icon::Playlist, word(Word::Playlists, cx), place)
        };
        let downloads = || Entry::new(Icon::Download, Icon::Download, "Downloads", Place::Downloads);

        let has_you = !self.hidden.has(Part::GuideYou);
        // Usually the top bar leads there.
        let has_downloads = self.hidden.has(Part::DownloadsButton);
        self.small = vec![home(), subscriptions()];
        if has_you {
            self.small.push(history());
        }
        self.rows = vec![Row::Entry(home()), Row::Entry(subscriptions())];
        if !self.hidden.has(Part::ShortsInGuide) {
            self.small.insert(1, shorts());
            self.rows.insert(1, Row::Entry(shorts()));
        }
        if self.is_signed_in() && has_you {
            let you = Place::Feed(FeedKind::You);
            self.small.push(Entry::new(Icon::Account, Icon::Account, word(Word::You, cx), you));
            let watch_later = Place::Playlist("WL".into());
            let liked = Place::Playlist("LL".into());
            let your_videos = Place::Feed(FeedKind::YourVideos);
            self.rows.extend([
                Row::Line,
                Row::You,
                Row::Entry(history()),
                Row::Entry(playlists()),
                Row::Entry(Entry::new(Icon::YourVideos, Icon::YourVideos, "Your videos", your_videos)),
                Row::Entry(Entry::new(Icon::WatchLater, Icon::WatchLater, word(Word::WatchLater, cx), watch_later)),
                Row::Entry(Entry::new(Icon::Like, Icon::Liked, "Liked videos", liked)),
            ]);
        }
        if self.is_signed_in() {
            if has_downloads {
                self.rows.push(Row::Entry(downloads()));
            }
        } else {
            self.rows.push(Row::More);
            if self.is_unfolded {
                if has_you {
                    self.rows.push(Row::Entry(history()));
                }
                if has_downloads {
                    self.rows.push(Row::Entry(downloads()));
                }
                self.rows.extend([Row::Line, Row::SignIn]);
            }
        }
        if !self.channels.is_empty() && !self.hidden.has(Part::GuideSubscriptions) {
            let count = self.channels.len();
            let is_long = count > FIRST_CHANNELS + 1;
            let shown = if is_long && !self.is_expanded { FIRST_CHANNELS } else { count };
            self.rows.extend([Row::Line, Row::Header(word(Word::Subscriptions, cx))]);
            if self.is_folded {
                self.rows.push(Row::Uncover);
            } else {
                self.rows.extend((0..shown).map(Row::Channel));
            }
            if is_long && !self.is_folded {
                self.rows.push(if self.is_expanded { Row::ShowLess } else { Row::ShowMore });
            }
        }
        let is_group_hidden = |is_more| self.hidden.has(if is_more { Part::GuideMore } else { Part::GuideExplore });
        if self.is_signed_in() && !(is_group_hidden(false) && is_group_hidden(true)) {
            self.rows.extend([Row::Line, Row::More]);
        }
        if self.is_unfolded {
            let groups = self.explore.iter().enumerate();
            for (index, group) in groups.filter(|(_, group)| !is_group_hidden(group.is_more)) {
                self.rows.extend([Row::Line, Row::ExploreTitle(index)]);
                self.rows.extend((0..group.entries.len()).map(|entry| Row::Explore(index, entry)));
            }
        }
        let top = self.list.logical_scroll_top();
        self.list.reset(self.rows.len());
        if top.item_ix < self.rows.len() {
            self.list.scroll_to(top);
        }
    }

    fn fold(&mut self, is_folded: bool, cx: &mut Context<Self>) {
        if self.is_folded != is_folded {
            self.is_folded = is_folded;
            self.arrange(cx);
            cx.notify();
        }
    }

    fn expand(&mut self, is_expanded: bool, cx: &mut Context<Self>) {
        self.is_expanded = is_expanded;
        self.arrange(cx);
        cx.notify();
    }

    fn unfold(&mut self, cx: &mut Context<Self>) {
        self.is_unfolded = !self.is_unfolded;
        // Without an account, nothing else needs the guide that YouTube sends.
        if self.is_unfolded && (self.has_failed || self.load.is_none()) {
            self.load(cx);
        }
        self.arrange(cx);
        cx.notify();
    }

    fn open_more_links(&mut self, position: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let entry = |(label, url)| MenuEntry::choice(label, false, move |_, cx| open_in_browser(url, cx));
        let entries = MORE_LINKS.map(entry).into();
        self.more_links.update(cx, |menu, cx| menu.open(position, entries, window, cx));
    }

    fn render_row(&mut self, index: usize, _: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let Some(row) = self.rows.get(index) else { return div().into_any_element() };
        let theme = cx.global::<Theme>();
        let row = match row {
            Row::Entry(entry) => {
                let is_selected = self.is_at(entry);
                let icon = if is_selected { entry.selected_icon } else { entry.icon };
                self.link(index, &entry.place, is_selected, cx)
                    .child(icon.view(24.0, theme.text))
                    .child(entry.label.clone())
                    .into_any_element()
            }
            Row::Header(label) => header(label.clone()).into_any_element(),
            Row::You => {
                let place = Place::Feed(FeedKind::You);
                self.link(index, &place, self.place == place, cx)
                    .gap_2()
                    .text_size(px(16.0))
                    .font_weight(FontWeight::MEDIUM)
                    .child(word(Word::You, cx))
                    .child(Icon::Forward.view(20.0, theme.text))
                    .into_any_element()
            }
            Row::ExploreTitle(group) => {
                let title = self.explore.get(*group).and_then(|group| group.title.clone());
                header(title.unwrap_or_default()).into_any_element()
            }
            Row::Explore(group, entry) => match self.explore.get(*group).and_then(|group| group.entries.get(*entry)) {
                Some(entry) => self.render_explore(index, entry, theme, cx).into_any_element(),
                None => div().into_any_element(),
            },
            // Reaches the edges, unlike the other rows.
            Row::Line => return div().py_3().child(div().h(px(1.0)).bg(theme.outline)).into_any_element(),
            Row::Channel(channel) => match self.channels.get(*channel) {
                Some(channel) => self.render_channel(index, channel, theme, cx).into_any_element(),
                None => div().into_any_element(),
            },
            Row::ShowMore => plain_row(index, theme)
                .child(Icon::ExpandMore.view(24.0, theme.text))
                .child(word(Word::ShowMore, cx))
                .on_click(cx.listener(|this, _, _, cx| this.expand(true, cx)))
                .into_any_element(),
            Row::ShowLess => plain_row(index, theme)
                .child(Icon::ExpandLess.view(24.0, theme.text))
                .child(word(Word::ShowLess, cx))
                .on_click(cx.listener(|this, _, _, cx| this.expand(false, cx)))
                .into_any_element(),
            Row::Uncover => plain_row(index, theme)
                .child(Icon::Streamer.view(24.0, theme.text))
                .child(div().flex_1().child("Show"))
                .child(Icon::ExpandMore.view(24.0, theme.text))
                .on_click(cx.listener(|this, _, _, cx| this.fold(false, cx)))
                .into_any_element(),
            Row::More => {
                let (label, arrow) =
                    if self.is_unfolded { ("Less", Icon::ExpandLess) } else { ("More", Icon::ExpandMore) };
                plain_row(index, theme)
                    .child(Icon::MoreHorizontal.view(24.0, theme.text))
                    .child(div().flex_1().child(label))
                    .child(arrow.view(24.0, theme.text))
                    .on_click(cx.listener(|this, _, _, cx| this.unfold(cx)))
                    .into_any_element()
            }
            Row::SignIn => render_sign_in(theme, cx).into_any_element(),
        };
        div().pl_3().pb(px(ROW_GAP)).child(row).into_any_element()
    }

    fn render_channel(&self, index: usize, channel: &Channel, theme: &Theme, cx: &Context<Self>) -> Stateful<Div> {
        let is_selected =
            matches!(&self.place, Place::Channel { id, .. } | Place::ChannelSearch { id, .. } if *id == channel.id);
        let avatar = channel.avatar.clone().map(|avatar| img(avatar).size_full().rounded_full());
        self.link(index, &Place::channel(&*channel.id), is_selected, cx)
            .when(!self.hidden.has(Part::ChannelPictures), |row| {
                row.child(div().size(px(24.0)).flex_none().rounded_full().bg(theme.chip).children(avatar))
            })
            .child(div().flex_1().truncate().child(channel.name.clone()))
            .when(channel.is_live, |row| row.child(Icon::Live.view(18.0, rgb(BRAND))))
            .when(!channel.is_live && channel.has_new, |row| {
                row.child(div().size(px(4.0)).flex_none().rounded_full().bg(theme.link))
            })
    }

    fn render_explore(&self, index: usize, entry: &ExploreEntry, theme: &Theme, cx: &Context<Self>) -> Stateful<Div> {
        let row = match &entry.target {
            ExploreTarget::Page(place) => self.link(index, place, entry.is_at(&self.place), cx),
            ExploreTarget::Web(url) => {
                let url = url.clone();
                plain_row(index, theme).on_click(move |_, _, cx| open_in_browser(&url, cx))
            }
        };
        row.child(entry.icon.view(24.0, theme.text)).child(div().min_w_0().truncate().child(entry.label.clone()))
    }

    fn link(&self, index: usize, place: &Place, is_selected: bool, cx: &Context<Self>) -> Stateful<Div> {
        let theme = cx.global::<Theme>();
        plain_row(index, theme)
            .when(is_selected, |row| row.bg(theme.chip).border_color(theme.chip_hover).font_weight(FontWeight::MEDIUM))
            .on_click(go_to(place, cx))
            .on_mouse_down(MouseButton::Right, open_menu(place, cx))
    }

    fn render_small(&self, cx: &Context<Self>) -> Div {
        let theme = cx.global::<Theme>();
        div().w(px(SMALL)).h_full().px_1().py_1().flex().flex_col().children(self.small.iter().enumerate().map(
            |(index, entry)| {
                let is_selected = self.is_at(entry);
                let icon = if is_selected { entry.selected_icon } else { entry.icon };
                let hover = theme.chip;
                reachable(div().id(("small-guide", index)), theme.text)
                    .h(px(74.0))
                    .flex_none()
                    .pt_4()
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap(px(6.0))
                    .rounded(px(10.0))
                    .cursor_pointer()
                    .hover(move |style| style.bg(hover))
                    .when(is_selected, |entry| entry.font_weight(FontWeight::MEDIUM))
                    .text_size(px(10.0))
                    .line_height(px(14.0))
                    .child(icon.view(24.0, theme.text))
                    .child(entry.label.clone())
                    .on_click(go_to(&entry.place, cx))
            },
        ))
    }

    fn render_full(&self, cx: &Context<Self>) -> Div {
        div()
            .w(px(FULL))
            .h_full()
            .flex()
            .flex_col()
            .child(list(self.list.clone(), cx.processor(Self::render_row)).w_full().flex_1().min_h_0().py_3())
            .when(!self.hidden.has(Part::GuideLinks), |guide| guide.child(self.render_footer(cx)))
    }

    fn render_footer(&self, cx: &Context<Self>) -> Div {
        let theme = cx.global::<Theme>();
        let hover = theme.text;
        let entry = |id, label| {
            div()
                .id(id)
                .tab_index(0)
                .cursor_pointer()
                .hover(move |style| style.text_color(hover))
                .focus_visible(|style| style.underline())
                .child(label)
        };
        let link = |id, label, url| entry(id, label).on_click(move |_, _, cx| open_in_browser(url, cx));
        let more = entry("more-links", "More").on_click(cx.listener(|this, event: &ClickEvent, window, cx| {
            this.open_more_links(event.position(), window, cx);
        }));
        div()
            .h(px(FOOTER))
            .flex_none()
            .pl_6()
            .pt_4()
            .flex()
            .flex_col()
            .items_start()
            .text_size(px(14.0))
            .line_height(px(20.0))
            .font_weight(FontWeight::MEDIUM)
            .text_color(theme.text_secondary)
            .child(link("how-it-works", "How YouTube works", HOW_IT_WORKS))
            .child(
                div()
                    .flex()
                    .gap_2()
                    .child(link("terms", "Terms", TERMS))
                    .child(link("privacy", "Privacy", PRIVACY))
                    .child(more),
            )
            .child(self.more_links.clone())
    }

    // Comes in from the side. Once it's leaving, the page behind it has the mouse again.
    fn render_drawer(&self, look: Look, window: &Window, cx: &Context<Self>) -> Div {
        look.follow(window);
        let view = window.viewport_size();
        let guide = self
            .render_full(cx)
            .bg(cx.global::<Theme>().background)
            .absolute()
            .top_0()
            .left(px(-FULL * (1.0 - look.value)));
        let shade = div()
            .absolute()
            .top_0()
            .left_0()
            .w(view.width)
            .h(view.height - px(TOP_BAR))
            .overflow_hidden()
            .bg(black(0.5 * look.value));
        if look.is_leaving {
            return shade.child(guide);
        }
        shade.occlude().child(guide.on_mouse_down_out(cx.listener(|this, event: &MouseDownEvent, window, cx| {
            // The button there closes the drawer by itself.
            if !is_at_guide_button(event.position, SMALL, window, cx) {
                this.close_drawer(cx);
            }
        })))
    }
}

impl Entry {
    fn new(icon: Icon, selected_icon: Icon, label: impl Into<SharedString>, place: Place) -> Self {
        Self { icon, selected_icon, label: label.into(), place }
    }
}

impl From<Subscription> for Channel {
    fn from(channel: Subscription) -> Self {
        Self {
            id: channel.id.into(),
            name: channel.name.into(),
            avatar: channel.avatar.map(Into::into),
            is_live: channel.is_live,
            has_new: channel.has_new,
        }
    }
}

fn go_to(place: &Place, cx: &Context<Guide>) -> impl Fn(&ClickEvent, &mut Window, &mut App) + 'static {
    let place = place.clone();
    cx.listener(move |_, _, _, cx| cx.emit(PageEvent::Go(place.clone())))
}

fn open_menu(place: &Place, cx: &Context<Guide>) -> impl Fn(&MouseDownEvent, &mut Window, &mut App) + 'static {
    let place = place.clone();
    cx.listener(move |_, event: &MouseDownEvent, _, cx| {
        let menu = match &place {
            Place::Channel { id, .. } => ContextMenu::channel(event.position, id),
            Place::Playlist(id) => ContextMenu::playlist(event.position, id),
            _ => return,
        };
        cx.emit(PageEvent::Menu(menu));
    })
}

fn header(label: SharedString) -> Div {
    div().h(px(ROW)).px_3().flex().items_center().text_size(px(16.0)).font_weight(FontWeight::MEDIUM).child(label)
}

fn plain_row(index: usize, theme: &Theme) -> Stateful<Div> {
    let hover = theme.chip;
    reachable(div().id(("guide", index)), theme.text)
        .h(px(ROW))
        .w(px(ROW_WIDTH))
        .px(px(ROW_PADDING))
        .flex()
        .items_center()
        .gap_6()
        .rounded_full()
        .border_1()
        .border_color(transparent_black())
        .text_size(px(14.0))
        .cursor_pointer()
        .hover(move |style| style.bg(hover))
}

fn render_sign_in(theme: &Theme, cx: &Context<Guide>) -> Div {
    div()
        .px_3()
        .py_1()
        .flex()
        .flex_col()
        .items_start()
        .gap_3()
        .text_size(px(14.0))
        .line_height(px(20.0))
        .child(word(Word::SignInOffer, cx))
        .child(
            outlined("guide-sign-in", theme)
                .text_color(theme.link)
                .child(Icon::Account.view(24.0, theme.link))
                .child(word(Word::SignIn, cx))
                .on_click(cx.listener(|_, _, _, cx| cx.emit(PageEvent::SignIn))),
        )
}

fn has_room(window: &Window) -> bool {
    f32::from(window.viewport_size().width) >= FULL_FROM
}

fn width(window: &Window, cx: &App) -> f32 {
    if has_room(window) && cx.global::<Settings>().guide_open {
        FULL
    } else if f32::from(window.viewport_size().width) >= SMALL_FROM {
        SMALL
    } else {
        0.0
    }
}

// The room for every page except a video's, which has no guide beside it.
pub fn page_width(window: &Window, cx: &App) -> f32 {
    f32::from(window.viewport_size().width) - width(window, cx)
}

impl Render for Guide {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let width = if self.is_beside() { width(window, cx) } else { 0.0 };
        // The window may have grown since it was opened.
        if has_room(window) && self.is_beside() {
            self.drawer = None;
            self.drawer_look = Presence::panel();
        }
        let beside = if width == FULL {
            Some(self.render_full(cx).bg(cx.global::<Theme>().page()))
        } else if width == SMALL {
            Some(self.render_small(cx))
        } else {
            None
        };
        div()
            .h_full()
            .flex_none()
            .w(px(width))
            .children(beside.map(|guide| guide.opacity(self.entrance.follow(window, cx))))
            .children(self.drawer_look.look(cx).map(|look| self.render_drawer(look, window, cx)))
    }
}

use std::cell::Cell;
use std::rc::Rc;

use ferristube_backend::{Word, word};
use ferristube_innertube::{ChannelPage, TabKind, is_same_tab};
use ferristube_tidy::Part;
use ferristube_ui::is_shorts_tab;
use gpui::prelude::*;
use gpui::{
    App, Context, Div, Entity, EventEmitter, FocusHandle, Focusable, FontWeight, ImageSource, KeyDownEvent,
    MouseButton, MouseDownEvent, ObjectFit, Pixels, SharedString, Stateful, Subscription, Window, div, img, px,
};

use crate::browser::open_in_browser;
use crate::buttons::{BUTTON_ICON, pill};
use crate::cards::{avatar, hides_counts};
use crate::context_menu::ContextMenu;
use crate::extensions::hides;
use crate::feed_view::{HEAD_SPOT, MARGIN};
use crate::find::Texts;
use crate::fonts::Headline;
use crate::form::{focusable, reachable_text};
use crate::guide::page_width;
use crate::icons::Icon;
use crate::navigation::{PageEvent, Place};
use crate::placeholder::{bar, block, circle};
use crate::streamer::{Streamer, YOU, is_hidden_channel, without_handles};
use crate::strip::Strip;
use crate::subscribe_button::{SubscribeButton, SubscribeEvent};
use crate::text_input::TextInput;
use crate::theme::Theme;
use crate::tooltip::tooltip;

const BANNER_ASPECT: f32 = 1070.0 / 172.5;
const BANNER_RADIUS: f32 = 16.0;
// The website's page is as wide as this many of its small cards.
const COLUMN: f32 = 214.0;
const MAX_COLUMNS: f32 = 6.0;
// Below this the website makes the avatar and the name smaller.
const LARGE_FROM: f32 = 792.0;
const TABS: f32 = 48.0;
const MIN_TAB: f32 = 48.0;
const FEED_OUTSET: f32 = 10.0;
const BELOW_INFO: f32 = 12.0;
const FACT_ICON: f32 = 14.0;
const ARROW: f32 = 40.0;
const LINK_ICON: f32 = 16.0;
const SEARCH: f32 = 200.0;
pub const PINNED_TABS: &str = "pinned-tabs";

pub struct ChannelHeader {
    subscribe: Entity<SubscribeButton>,
    channel: Option<Channel>,
    // What is selected until YouTube says which tabs there are.
    tab: Option<String>,
    // What was searched for, while its results are open.
    query: Option<SharedString>,
    search: Entity<TextInput>,
    magnifier: FocusHandle,
    is_typing: bool,
    // The page shows the tabs a second time then, and the field can only be in one place.
    pub is_pinned: bool,
    strip: Strip,
    // How far the tabs are below the top of the header.
    tabs_top: Rc<Cell<Pixels>>,
    _subscription: Subscription,
}

pub enum HeaderEvent {
    Page(PageEvent),
    Tab(Option<String>),
    Search(String),
    About,
}

struct Channel {
    id: SharedString,
    name: SharedString,
    handle: Option<SharedString>,
    facts: Vec<SharedString>,
    summary: SharedString,
    description: Option<String>,
    link: Option<(SharedString, SharedString)>,
    more_links: Option<SharedString>,
    community: Option<(SharedString, SharedString)>,
    avatar: Option<ImageSource>,
    banner: Option<ImageSource>,
    is_verified: bool,
    tabs: Vec<Tab>,
    search: Option<String>,
    // The one a channel opens with.
    first_tab: Option<String>,
}

struct Tab {
    name: SharedString,
    address: SharedString,
    // Nothing for one that only the website has.
    params: Option<String>,
}

impl EventEmitter<HeaderEvent> for ChannelHeader {}

impl ChannelHeader {
    pub fn new(cx: &mut Context<Self>) -> Self {
        let subscribe = cx.new(SubscribeButton::new);
        let subscription = cx.subscribe(&subscribe, |_, _, event, cx| {
            if let SubscribeEvent::Page(event) = event {
                cx.emit(HeaderEvent::Page(event.clone()));
            }
        });
        Self {
            subscribe,
            _subscription: subscription,
            channel: None,
            tab: None,
            query: None,
            search: cx.new(|cx| TextInput::new(word(Word::Search, cx), cx)),
            magnifier: cx.focus_handle().tab_index(0).tab_stop(true),
            is_typing: false,
            is_pinned: false,
            strip: Strip::default(),
            tabs_top: Rc::default(),
        }
    }

    // `is_first` says that no tab was asked for, so the selected one is what the channel opens with.
    pub fn set(&mut self, page: ChannelPage, is_first: bool, cx: &mut Context<Self>) {
        let selected = page.tabs.iter().find(|tab| tab.is_selected).filter(|_| is_first);
        let first_tab = selected.or(page.tabs.first()).and_then(|tab| params_of(&tab.kind));
        let summary = page.description.as_deref().unwrap_or("More about this channel");
        let (id, name) = (SharedString::from(page.id), SharedString::from(page.name));
        self.subscribe.update(cx, |button, cx| {
            button.set(id.clone(), name.clone(), page.is_subscribed, page.bell, cx);
        });
        self.channel = Some(Channel {
            id,
            name,
            handle: page.handle.map(Into::into),
            facts: page
                .details
                .iter()
                .flat_map(|details| details.split(" • "))
                .map(|fact| number_of(fact).to_owned().into())
                .collect(),
            summary: summary.split_whitespace().collect::<Vec<_>>().join(" ").into(),
            description: page.description,
            link: page.link.map(|link| (link.label.into(), link.url.into())),
            more_links: page.more_links.map(Into::into),
            community: page.community.map(|community| (community.label.into(), community.url.into())),
            avatar: page.avatar.map(Into::into),
            banner: page.banner.map(Into::into),
            is_verified: page.is_verified,
            tabs: page
                .tabs
                .into_iter()
                .map(|tab| Tab { params: params_of(&tab.kind), name: tab.name.into(), address: tab.address.into() })
                .collect(),
            search: page.search,
            first_tab,
        });
        let tab = self.tab.take();
        self.tab = self.tab_key(tab);
        cx.notify();
    }

    pub fn select(&mut self, tab: Option<String>, cx: &mut Context<Self>) {
        self.tab = tab;
        self.query = None;
        self.is_typing = false;
        self.search.update(cx, |search, cx| search.set_text("", cx));
        cx.notify();
    }

    pub fn select_search(&mut self, query: &str, cx: &mut Context<Self>) {
        let query = SharedString::from(query.to_owned());
        self.search.update(cx, |search, cx| search.set_text(query.clone(), cx));
        self.query = Some(query);
        self.is_typing = true;
        cx.notify();
    }

    // For `YouTube::search_channel`.
    pub fn search_params(&self) -> Option<String> {
        self.channel.as_ref()?.search.clone()
    }

    // Of the tab about the channel's memberships, which has things that only the website shows.
    pub fn membership_address(&self, params: &str) -> Option<SharedString> {
        let tab = self.channel.as_ref()?.tabs.iter().find(|tab| tab.params.as_deref() == Some(params))?;
        tab.address.ends_with("/membership").then(|| tab.address.clone())
    }

    fn on_search_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        match event.keystroke.key.as_str() {
            "enter" => {
                let query = self.search.read(cx).text().trim().to_owned();
                if !query.is_empty() {
                    cx.emit(HeaderEvent::Search(query));
                }
            }
            "escape" if self.is_typing => {
                self.is_typing = false;
                self.search.update(cx, |search, cx| search.set_text(self.query.clone().unwrap_or_default(), cx));
                window.focus(&self.magnifier, cx);
                cx.notify();
            }
            _ => return,
        }
        cx.stop_propagation();
    }

    // `is_here` says whether these are the tabs that the person sees.
    fn render_search(&self, is_here: bool, theme: &Theme, cx: &Context<Self>) -> Stateful<Div> {
        let is_selected = self.query.is_some();
        let hover = theme.chip;
        let color = if is_selected { theme.text } else { theme.text_secondary };
        let button = focusable("search-channel", theme)
            .when(is_here, |button| button.track_focus(&self.magnifier))
            .size(px(ARROW))
            .ml(px(4.0))
            .flex()
            .items_center()
            .justify_center()
            .rounded_full()
            .hover(move |style| style.bg(hover))
            .aria_label("Search this channel")
            .tooltip(tooltip("Search this channel"))
            .child(Icon::Search.view(24.0, color))
            .on_click(cx.listener(|this, _, window, cx| {
                this.is_typing = true;
                this.search.update(cx, |search, cx| search.set_placeholder(word(Word::Search, cx), cx));
                window.focus(&this.search.focus_handle(cx), cx);
                cx.notify();
            }));
        let field = (self.is_typing && is_here).then(|| {
            div()
                .w(px(SEARCH))
                .h(px(28.0))
                .border_b_1()
                .border_color(theme.text)
                .text_size(px(14.0))
                .line_height(px(20.0))
                .font_weight(FontWeight::NORMAL)
                .text_color(theme.text)
                .cursor_text()
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _, window, cx| window.focus(&this.search.focus_handle(cx), cx)),
                )
                .child(self.search.clone())
        });
        div()
            .id("search-tab")
            .h(px(TABS))
            .flex()
            .flex_none()
            .items_center()
            .gap_2()
            .on_key_down(cx.listener(Self::on_search_key))
            .child(button)
            .children(field)
    }

    // None for the tab a channel opens with, whichever way it is asked for.
    pub fn tab_key(&self, tab: Option<String>) -> Option<String> {
        let Some(channel) = &self.channel else { return tab };
        // Links from other pages have params of their own for the same tab.
        let own = |tab: &str| {
            let mut all = channel.tabs.iter().filter_map(|own| own.params.as_ref());
            all.find(|own| is_same_tab(own, tab)).cloned()
        };
        let tab = tab.map(|tab| own(&tab).unwrap_or(tab));
        tab.filter(|tab| Some(tab) != channel.first_tab.as_ref())
    }

    pub fn tabs_top(&self) -> Pixels {
        self.tabs_top.get()
    }

    // The page shows them a second time once the header has scrolled away.
    pub fn render_tabs(&self, id: &'static str, window: &Window, cx: &Context<Self>) -> Div {
        let theme = cx.global::<Theme>();
        let row = div().w_full().h(px(TABS)).border_b_1().border_color(theme.outline).bg(theme.page());
        let Some(channel) = &self.channel else { return row };
        let selected = self.tab.as_ref().or(channel.first_tab.as_ref()).filter(|_| self.query.is_none());
        let hides_shorts = hides(Part::ShortsOnChannels, cx);
        let is_selected = |tab: &Tab| tab.params.is_some() && selected == tab.params.as_ref();
        let is_for_shorts = |tab: &Tab| tab.params.as_deref().is_some_and(is_shorts_tab);
        let is_shown = |tab: &Tab| !hides_shorts || is_selected(tab) || !is_for_shorts(tab);
        let tabs = channel.tabs.iter().enumerate().filter(|(_, tab)| is_shown(tab)).map(|(index, tab)| {
            let is_selected = is_selected(tab);
            let (hover, line, focused) = (theme.text, theme.text_secondary, theme.chip);
            div()
                .id(("tab", index))
                .group("tab")
                .relative()
                .h(px(TABS))
                .flex()
                .flex_none()
                .items_center()
                .justify_center()
                .min_w(px(MIN_TAB))
                .cursor_pointer()
                .tab_index(0)
                .focus_visible(move |style| style.bg(focused))
                .when(!is_selected, |tab| tab.text_color(theme.text_secondary))
                .hover(move |style| style.text_color(hover))
                .when(tab.params.is_none(), |tab| tab.tooltip(tooltip("Opens in your browser")))
                .child(tab.name.clone())
                .child(
                    div()
                        .absolute()
                        .bottom_0()
                        .left_0()
                        .right_0()
                        .h(px(2.0))
                        .rounded_full()
                        .when(is_selected, |underline| underline.bg(theme.text))
                        .when(!is_selected, |underline| underline.group_hover("tab", move |style| style.bg(line))),
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    let Some(tab) = this.channel.as_ref().and_then(|channel| channel.tabs.get(index)) else { return };
                    match tab.params.clone() {
                        Some(params) => cx.emit(HeaderEvent::Tab(this.tab_key(Some(params)))),
                        None => open_in_browser(&tab.address, cx),
                    }
                }))
        });
        let line = div().gap_6().text_size(px(16.0)).font_weight(FontWeight::MEDIUM).children(tabs);
        let is_here = self.is_pinned == (id == PINNED_TABS);
        let line = line.children(channel.search.is_some().then(|| self.render_search(is_here, theme, cx)));
        let width = content_width(window, cx);
        row.child(self.strip.view(id, line, [width, width / 2.0, (TABS - ARROW) / 2.0], window, cx).mx_auto())
    }

    fn render_info(&self, channel: &Channel, is_large: bool, theme: &Theme, cx: &Context<Self>) -> Div {
        let open_menu = cx.listener(|this, event: &MouseDownEvent, _, cx| {
            let Some(channel) = &this.channel else { return };
            cx.stop_propagation();
            cx.emit(HeaderEvent::Page(PageEvent::Menu(ContextMenu::channel(event.position, &channel.id))));
        });
        let open_menu = Rc::new(open_menu);
        let (on_name, on_handle) = (open_menu.clone(), open_menu);
        // Only the tabs are left of the person's own channel then.
        let is_hidden = is_hidden_channel(Some(&channel.id), cx);
        let name = if is_hidden { YOU.into() } else { channel.name.clone() };
        let has_facts = !hides_counts(cx) && !is_hidden;
        let facts = channel.facts.iter().filter(|_| has_facts).enumerate().map(|(index, fact)| {
            let icon = [Icon::People, Icon::YourVideos].get(index).map(|icon| icon.view(FACT_ICON, theme.text));
            div().flex().items_center().gap_1().children(icon).child(fact.clone())
        });
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .text_size(px(14.0))
            .line_height(px(20.0))
            .text_color(theme.text_secondary)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .text_size(px(if is_large { 36.0 } else { 24.0 }))
                    .line_height(px(if is_large { 50.0 } else { 32.0 }))
                    .headline()
                    .text_color(theme.text)
                    .on_mouse_down(MouseButton::Right, move |event, window, cx| on_name(event, window, cx))
                    .child(div().min_w_0().truncate().child(name))
                    .when(channel.is_verified, |name| {
                        name.child(Icon::Verified.view(if is_large { 24.0 } else { 16.0 }, theme.text))
                    }),
            )
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap_x_2()
                    .pt(px(1.0))
                    .text_color(theme.text)
                    .children(channel.handle.clone().filter(|_| !is_hidden).map(|handle| {
                        div()
                            .font_weight(FontWeight::MEDIUM)
                            .on_mouse_down(MouseButton::Right, move |event, window, cx| on_handle(event, window, cx))
                            .child(handle)
                    }))
                    .children(facts),
            )
            .when(!is_hidden, |info| {
                info.child(self.render_summary(channel, theme, cx)).children(render_links(channel, theme, cx))
            })
    }

    // As others may see it.
    pub fn tell(&self, texts: &mut Texts, cx: &App) {
        let Some(channel) = &self.channel else { return };
        if is_hidden_channel(Some(&channel.id), cx) {
            return;
        }
        texts.add_at(HEAD_SPOT, &channel.name);
        channel.handle.iter().for_each(|handle| texts.add_at(HEAD_SPOT, handle));
        texts.add_at(HEAD_SPOT, &without_handles(&channel.summary, cx));
    }

    fn render_summary(&self, channel: &Channel, theme: &Theme, cx: &Context<Self>) -> Stateful<Div> {
        reachable_text(div().id("summary"), theme.text)
            .flex()
            .pt_3()
            .cursor_pointer()
            .on_click(cx.listener(|_, _, _, cx| cx.emit(HeaderEvent::About)))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(|this, event: &MouseDownEvent, _, cx| {
                    let description = this.channel.as_ref().and_then(|channel| channel.description.clone());
                    let Some(description) = description else { return };
                    cx.stop_propagation();
                    cx.emit(HeaderEvent::Page(PageEvent::Menu(ContextMenu::text(event.position, description))));
                }),
            )
            .child(div().min_w_0().truncate().child(without_handles(&channel.summary, cx)))
            .child(
                div()
                    .flex_none()
                    .pl_1()
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(theme.text)
                    .child(format!("...{}", word(Word::MoreInList, cx))),
            )
    }
}

impl Render for ChannelHeader {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.global::<Theme>();
        let width = content_width(window, cx);
        let is_large = page_width(window, cx) >= LARGE_FROM;
        let avatar_size = if is_large { 160.0 } else { 72.0 };
        let Some(channel) = &self.channel else { return placeholder(width, is_large, avatar_size, theme) };
        let is_hidden = is_hidden_channel(Some(&channel.id), cx);
        let community = channel.community.clone().filter(|_| !is_hidden).map(|(label, url)| {
            pill("community", theme)
                .child(Icon::People.view(BUTTON_ICON, theme.text))
                .child(label)
                .on_click(move |_, _, cx| open_in_browser(&url, cx))
        });
        let is_own = !is_hidden && cx.global::<Streamer>().me().has_channel(&channel.id);
        let studio = |id, label: &'static str, page: &str| {
            let url = format!("https://studio.youtube.com/channel/{}/{page}", channel.id);
            let hint = SharedString::from(format!("{label} (opens in browser)"));
            pill(id, theme)
                .aria_label(hint.clone())
                .tooltip(tooltip(hint))
                .child(label)
                .on_click(move |_, _, cx| open_in_browser(&url, cx))
        };
        let own = is_own.then(|| {
            let customize = studio("customize-channel", "Customize channel", "editing/profile");
            [customize, studio("manage-videos", "Manage videos", "videos")]
        });
        let subscribe = (!is_own).then(|| self.subscribe.clone());
        let buttons = div().flex().flex_wrap().gap_2().pt(px(14.0));
        let buttons = buttons.children(own.into_iter().flatten()).children(subscribe).children(community);
        let (beside, below) = if is_large { (Some(buttons), None) } else { (None, Some(buttons)) };

        let banner = channel.banner.clone().filter(|_| !is_hidden).map(|banner| {
            div().w_full().h(px(width / BANNER_ASPECT)).rounded(px(BANNER_RADIUS)).bg(theme.chip).child(
                img(banner)
                    .size_full()
                    .aspect_ratio(BANNER_ASPECT)
                    .rounded(px(BANNER_RADIUS))
                    .object_fit(ObjectFit::Cover),
            )
        });
        let about = div()
            .w(px(width))
            .mx_auto()
            .children(banner)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_4()
                    .pt_4()
                    .when(!hides(Part::ChannelPictures, cx), |row| {
                        row.child(avatar(channel.avatar.as_ref().filter(|_| !is_hidden), avatar_size, theme))
                    })
                    .child(
                        self.render_info(channel, is_large, theme, cx)
                            .text_spot(HEAD_SPOT)
                            .children(beside)
                            .when(is_large, |info| info.pb(px(BELOW_INFO))),
                    ),
            )
            .children(below.map(|buttons| buttons.pb(px(BELOW_INFO))));

        let tabs_top = self.tabs_top.clone();
        div()
            .w_full()
            .on_children_prepainted(move |bounds, _, _| {
                if let [about, tabs] = bounds.as_slice() {
                    tabs_top.set(tabs.origin.y - about.origin.y);
                }
            })
            .child(about)
            .child(self.render_tabs("tabs", window, cx))
    }
}

// Most channels have a banner.
fn placeholder(width: f32, is_large: bool, avatar_size: f32, theme: &Theme) -> Div {
    let (name, below) = if is_large { (50.0, BELOW_INFO) } else { (32.0, 0.0) };
    let info = div()
        .flex_1()
        .min_w_0()
        .pb(px(below))
        .child(bar(0.4, name - 16.0, name, theme))
        .child(bar(0.3, 14.0, 21.0, theme))
        .child(bar(0.6, 14.0, 32.0, theme))
        .child(bar(0.35, 14.0, 32.0, theme))
        .when(is_large, |info| info.child(div().pt(px(14.0)).child(block(104.0, 36.0, 18.0, theme))));
    let about = div()
        .w(px(width))
        .mx_auto()
        .child(block(width, width / BANNER_ASPECT, BANNER_RADIUS, theme))
        .child(div().flex().items_center().gap_4().pt_4().child(circle(avatar_size, theme)).child(info))
        .when(!is_large, |about| {
            about.child(div().pt(px(14.0)).pb(px(BELOW_INFO)).child(block(104.0, 36.0, 18.0, theme)))
        });
    let tabs = div().w(px(width)).h_full().mx_auto().flex().items_center().gap_6();
    let tabs = tabs.children([48.0, 56.0, 52.0, 72.0].map(|width| block(width, 16.0, 4.0, theme)));
    div().w_full().child(about).child(div().h(px(TABS)).border_b_1().border_color(theme.outline).child(tabs))
}

fn params_of(tab: &TabKind) -> Option<String> {
    match tab {
        TabKind::Page(params) => Some(params.clone()),
        TabKind::Website => None,
    }
}

// The icon beside it says what the number counts.
fn number_of(fact: &str) -> &str {
    match fact.split_once(' ') {
        Some((number, "subscriber" | "subscribers" | "video" | "videos")) => number,
        _ => fact,
    }
}

fn render_links(channel: &Channel, theme: &Theme, cx: &Context<ChannelHeader>) -> Option<Div> {
    let (label, url) = channel.link.clone()?;
    let menu_url = url.clone();
    let more = channel.more_links.clone().map(|more| {
        reachable_text(div().id("more-links"), theme.text)
            .flex_none()
            .cursor_pointer()
            .font_weight(FontWeight::MEDIUM)
            .text_color(theme.text)
            .child(more)
            .on_click(cx.listener(|_, _, _, cx| cx.emit(HeaderEvent::About)))
    });
    let link = reachable_text(div().id("link"), theme.text)
        .min_w_0()
        .cursor_pointer()
        .text_color(theme.link)
        .flex()
        .items_center()
        .gap(px(3.0))
        .child(Icon::Link.view(LINK_ICON, theme.link))
        .child(div().min_w_0().truncate().child(label))
        .on_click(cx.listener(move |_, _, _, cx| match Place::at(&url) {
            Some(place) => cx.emit(HeaderEvent::Page(PageEvent::Go(place))),
            None => open_in_browser(&url, cx),
        }))
        .on_mouse_down(
            MouseButton::Right,
            cx.listener(move |_, event: &MouseDownEvent, _, cx| {
                cx.stop_propagation();
                let menu = ContextMenu::link(event.position, menu_url.to_string());
                cx.emit(HeaderEvent::Page(PageEvent::Menu(menu)));
            }),
        );
    Some(div().flex().gap_1().pt_3().child(link).children(more))
}

fn content_width(window: &Window, cx: &App) -> f32 {
    let room = page_width(window, cx) - 2.0 * MARGIN;
    if room < 3.0 * COLUMN { room } else { (room / COLUMN).floor().min(MAX_COLUMNS) * COLUMN }
}

// Beside a channel's videos, which are a little wider than its header.
pub fn channel_margin(window: &Window, cx: &App) -> f32 {
    ((page_width(window, cx) - content_width(window, cx)) / 2.0 - FEED_OUTSET).max(MARGIN)
}

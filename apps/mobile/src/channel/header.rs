use std::cell::Cell;
use std::rc::Rc;

use ferristube_innertube::{ChannelPage as Found, TabKind, is_same_tab};
use ferristube_tidy::Part;
use ferristube_ui::icons::Icon;
use ferristube_ui::is_shorts_tab;
use ferristube_ui::theme::Theme;
use gpui::prelude::*;
use gpui::{
    Context, Div, Entity, EventEmitter, FontWeight, ImageSource, ObjectFit, Pixels, Role, ScrollHandle, SharedString,
    Subscription, Window, canvas, div, img, px, relative,
};

use crate::destination::{Destination, PageEvent, emits};
use crate::subscribe_button::{Shape, SubscribeButton};
use crate::tools::hides;
use crate::video_row::avatar;

// The website's own shape. The rest is guessed.
const BANNER: f32 = 1070.0 / 172.5;
const SIDE: f32 = 12.0;
const RADIUS: f32 = 12.0;
const PICTURE: f32 = 72.0;
pub const TABS: f32 = 48.0;
const TAB_SPACE: f32 = 12.0;
const LINE: f32 = 2.0;
// Between the parts, as YouTube sends them.
const SENT_DOT: &str = " • ";

pub enum HeaderEvent {
    // Nothing for the one that the channel opens with.
    Tab(Option<String>),
    About,
}

// Everything above a channel's videos. Its tabs are drawn a second time once they'd be out of sight.
pub struct ChannelHeader {
    channel: Option<Channel>,
    tab: Option<String>,
    // What was searched for has no tab.
    is_searching: bool,
    // How far the tabs are below the top.
    tabs_top: Rc<Cell<Pixels>>,
    scrolls: [ScrollHandle; 2],
}

struct Channel {
    name: SharedString,
    is_verified: bool,
    handle: Option<SharedString>,
    numbers: Option<SharedString>,
    summary: SharedString,
    link: Option<(SharedString, Destination)>,
    more_links: Option<SharedString>,
    avatar: Option<ImageSource>,
    banner: Option<ImageSource>,
    button: Entity<SubscribeButton>,
    tabs: Vec<Tab>,
    first_tab: Option<String>,
    _button: Subscription,
}

struct Tab {
    name: SharedString,
    params: Option<String>,
    // For one that only the website has.
    address: String,
}

impl EventEmitter<HeaderEvent> for ChannelHeader {}
impl EventEmitter<PageEvent> for ChannelHeader {}

impl ChannelHeader {
    pub fn new() -> Self {
        Self {
            channel: None,
            tab: None,
            is_searching: false,
            tabs_top: Rc::default(),
            scrolls: [ScrollHandle::new(), ScrollHandle::new()],
        }
    }

    // `is_first` says that no tab was asked for, so the selected one is what the channel opens with.
    pub fn set(&mut self, page: &Found, is_first: bool, cx: &mut Context<Self>) {
        let selected = page.tabs.iter().find(|tab| tab.is_selected).filter(|_| is_first);
        let first_tab = selected.or(page.tabs.first()).and_then(|tab| params_of(&tab.kind));
        let summary = page.description.as_deref().unwrap_or("About");
        let (id, name) = (SharedString::from(&page.id), SharedString::from(&page.name));
        let button = cx.new({
            let name = name.clone();
            |cx| SubscribeButton::new(id, name, page.is_subscribed, page.bell.clone(), Shape::Wide, cx)
        });
        let events = cx.subscribe(&button, |_, _, event: &PageEvent, cx| cx.emit(event.clone()));
        let numbers = page.details.as_ref().map(|details| details.replace(SENT_DOT, " · ").into());
        self.channel = Some(Channel {
            name,
            is_verified: page.is_verified,
            handle: page.handle.clone().map(Into::into),
            numbers,
            summary: summary.split_whitespace().collect::<Vec<_>>().join(" ").into(),
            link: page.link.as_ref().map(|link| {
                let page = Destination::at(&link.url).unwrap_or_else(|| Destination::Outside(link.url.clone()));
                (link.label.clone().into(), page)
            }),
            more_links: page.more_links.clone().map(Into::into),
            avatar: page.avatar.clone().map(Into::into),
            banner: page.banner.clone().map(Into::into),
            button,
            tabs: page
                .tabs
                .iter()
                .map(|tab| Tab {
                    name: tab.name.clone().into(),
                    params: params_of(&tab.kind),
                    address: tab.address.clone(),
                })
                .collect(),
            first_tab,
            _button: events,
        });
        let tab = self.tab.take();
        self.tab = self.tab_key(tab);
        cx.notify();
    }

    pub fn select(&mut self, tab: Option<String>, is_searching: bool, cx: &mut Context<Self>) {
        self.tab = tab;
        self.is_searching = is_searching;
        cx.notify();
    }

    // Nothing for the tab that the channel opens with, whichever way it's asked for.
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

    pub fn render_tabs(&self, is_pinned: bool, theme: &Theme, cx: &Context<Self>) -> impl IntoElement + use<> {
        let selected = self.channel.as_ref().and_then(|channel| self.tab.as_ref().or(channel.first_tab.as_ref()));
        let selected = selected.filter(|_| !self.is_searching);
        let tabs = self.channel.iter().flat_map(|channel| &channel.tabs).enumerate();
        let hides_shorts = hides(Part::ShortsOnChannels, cx);
        // The one that somebody opened from a link stays.
        let is_shown = |tab: &Tab| {
            let is_open = tab.params.is_some() && selected == tab.params.as_ref();
            !hides_shorts || is_open || !tab.params.as_deref().is_some_and(is_shorts_tab)
        };
        let tabs = tabs.filter(|(_, tab)| is_shown(tab)).map(|(index, tab)| {
            let is_selected = tab.params.is_some() && selected == tab.params.as_ref();
            let line = div().absolute().left_0().bottom_0().w_full().h(px(LINE)).rounded_full().bg(theme.text);
            div()
                .id(("tab", index))
                .role(Role::Tab)
                .aria_label(tab.name.clone())
                .aria_selected(is_selected)
                .relative()
                .flex_none()
                .h_full()
                .px(px(TAB_SPACE))
                .flex()
                .items_center()
                .when(!is_selected, |tab| tab.text_color(theme.text_secondary))
                .active(|tab| tab.opacity(0.7))
                .on_click(cx.listener(move |this, _, _, cx| {
                    let Some(tab) = this.channel.as_ref().and_then(|channel| channel.tabs.get(index)) else { return };
                    match tab.params.clone() {
                        Some(params) => cx.emit(HeaderEvent::Tab(this.tab_key(Some(params)))),
                        None => cx.emit(PageEvent::Go(Destination::Outside(tab.address.clone()))),
                    }
                }))
                .child(tab.name.clone())
                .when(is_selected, |tab| tab.child(line))
        });
        div()
            .id(if is_pinned { "pinned-tabs" } else { "tabs" })
            .w_full()
            .h(px(TABS))
            .flex()
            .overflow_x_scroll()
            .restrict_scroll_to_axis()
            .track_scroll(&self.scrolls[usize::from(is_pinned)])
            .bg(theme.background)
            .border_b_1()
            .border_color(theme.outline)
            .text_size(px(15.0))
            .font_weight(FontWeight::MEDIUM)
            .children(tabs)
    }

    fn render_channel(&self, channel: &Channel, theme: &Theme, cx: &Context<Self>) -> Div {
        let banner = channel.banner.clone().map(|banner| {
            div().px(px(SIDE)).pb_3().child(
                div().w_full().aspect_ratio(BANNER).rounded(px(RADIUS)).overflow_hidden().bg(theme.chip).child(
                    img(banner).size_full().aspect_ratio(BANNER).rounded(px(RADIUS)).object_fit(ObjectFit::Cover),
                ),
            )
        });
        let name = div()
            .flex()
            .items_center()
            .gap_1()
            .child(
                div()
                    .min_w_0()
                    .line_clamp(2)
                    .text_ellipsis()
                    .text_size(px(22.0))
                    .line_height(px(28.0))
                    .font_weight(FontWeight::BOLD)
                    .child(channel.name.clone()),
            )
            .when(channel.is_verified, |name| name.child(Icon::Verified.view(16.0, theme.text_secondary)));
        let small = |text: SharedString| div().truncate().text_size(px(12.0)).line_height(px(18.0)).child(text);
        let words = div()
            .flex_1()
            .min_w_0()
            .child(name)
            .children(channel.handle.clone().map(|handle| small(handle).font_weight(FontWeight::MEDIUM)))
            .children(channel.numbers.clone().map(|numbers| small(numbers).text_color(theme.text_secondary)));
        let about = div()
            .id("about")
            .role(Role::Button)
            .aria_label("About this channel")
            .px(px(SIDE))
            .py_2()
            .flex()
            .items_center()
            .text_size(px(14.0))
            .line_height(px(20.0))
            .text_color(theme.text_secondary)
            .active(|about| about.opacity(0.7))
            .on_click(cx.listener(|_, _, _, cx| cx.emit(HeaderEvent::About)))
            .child(div().min_w_0().truncate().child(channel.summary.clone()))
            .child(div().flex_none().pl_1().text_color(theme.text).font_weight(FontWeight::MEDIUM).child("...more"));
        let link = channel.link.as_ref().map(|(label, page)| {
            let more = channel.more_links.clone().map(|more| {
                div()
                    .id("more-links")
                    .flex_none()
                    .pl_1()
                    .on_click(cx.listener(|_, _, _, cx| cx.emit(HeaderEvent::About)))
                    .child(more)
            });
            let open = emits(PageEvent::Go(page.clone()), cx);
            let link = div().id("link").role(Role::Link).aria_label(label.clone()).min_w_0().truncate();
            let link = link.text_color(theme.link).on_click(open).child(label.clone());
            div().px(px(SIDE)).pb_2().flex().text_size(px(14.0)).line_height(px(20.0)).child(link).children(more)
        });
        div()
            .w_full()
            .pt_1()
            .children(banner)
            .child(
                div()
                    .px(px(SIDE))
                    .flex()
                    .items_center()
                    .gap_4()
                    .child(avatar(channel.avatar.clone(), PICTURE, theme))
                    .child(words),
            )
            .child(about)
            .children(link)
            .child(div().px(px(SIDE)).py_2().child(channel.button.clone()))
    }
}

fn params_of(kind: &TabKind) -> Option<String> {
    match kind {
        TabKind::Page(params) => Some(params.clone()),
        TabKind::Website => None,
    }
}

// Where everything will be, while it loads.
fn waiting(theme: &Theme) -> Div {
    let bar = |share: f32| div().h(px(16.0)).w(relative(share)).rounded(px(4.0)).bg(theme.chip);
    div()
        .w_full()
        .pt_1()
        .child(div().px(px(SIDE)).pb_3().child(div().w_full().aspect_ratio(BANNER).rounded(px(RADIUS)).bg(theme.chip)))
        .child(
            div()
                .px(px(SIDE))
                .pb_4()
                .flex()
                .items_center()
                .gap_4()
                .child(avatar(None, PICTURE, theme))
                .child(div().flex_1().flex().flex_col().gap_2().child(bar(0.7)).child(bar(0.4))),
        )
}

impl Render for ChannelHeader {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.global::<Theme>();
        let above = match &self.channel {
            Some(channel) => self.render_channel(channel, theme, cx),
            None => waiting(theme),
        };
        let tabs_top = self.tabs_top.clone();
        let measure = canvas(move |bounds, _, _| tabs_top.set(bounds.size.height), |_, (), _, _| {});
        div()
            .w_full()
            .child(above.relative().child(measure.absolute().inset_0()))
            .child(self.render_tabs(false, theme, cx))
    }
}

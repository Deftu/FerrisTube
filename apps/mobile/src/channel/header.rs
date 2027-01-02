use std::cell::Cell;
use std::rc::Rc;

use ferristube_backend::{Word, word};
use ferristube_innertube::{ChannelPage as Found, TabKind, is_same_tab};
use ferristube_text as text;
use ferristube_tidy::Part;
use ferristube_ui::icons::Icon;
use ferristube_ui::is_shorts_tab;
use ferristube_ui::theme::{Theme, black};
use gpui::prelude::*;
use gpui::{
    Context, Div, Entity, EventEmitter, FontWeight, Hsla, ImageSource, Img, ObjectFit, Pixels, Role, ScrollHandle,
    SharedString, Subscription, Window, canvas, div, img, linear_color_stop, linear_gradient, px,
};

use crate::destination::{Destination, PageEvent, emits};
use crate::letters::{are_large, around};
use crate::motion::PICTURE as PICTURE_FADES;
use crate::press::Touchable;
use crate::subscribe_button::{Shape, SubscribeButton};
use crate::tone::{Tone, on_tone};
use crate::tools::hides;
use crate::top_bar::TOP_BAR;
use crate::video_row::avatar;
use crate::wide::{READ, is_large, page_width};

// Measured on YouTube's own drawing of July 2026: the banner reaches up behind the clock and fades into the page, and all
// the rest is in the middle.
const BANNER: f32 = 176.0;
const FADES: f32 = 72.0;
// On a large window: as high as a channel's banner is for its width, up to this, and how wide Subscribe is.
const BANNER_SHAPE: f32 = 0.16;
const MOST_BANNER: f32 = 240.0;
const BUTTON: f32 = 360.0;
const PICTURE: f32 = 72.0;
const RIM: f32 = 3.0;
const SIDE: f32 = 16.0;
// Of the channel's name: its size and its line.
const NAME: (f32, f32) = (26.0, 32.0);
const LETTERS: f32 = 14.0;
const LETTERS_LINE: f32 = 20.0;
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
    // How far the tabs are below the bar with the buttons.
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
    tone: Option<Tone>,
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
        let summary = page.description.as_deref().unwrap_or(text::channel::ABOUT.get());
        let (id, name) = (SharedString::from(&page.id), SharedString::from(&page.name));
        let button = cx.new({
            let name = name.clone();
            |cx| SubscribeButton::new(id, name, page.is_subscribed, page.bell.clone(), Shape::Wide, cx)
        });
        // Another tab brings the same banner again. If it's another one, its picture says so once it's there.
        let tone = self.channel.as_ref().and_then(|known| known.tone).filter(|_| page.banner.is_some());
        button.update(cx, |button, cx| button.tint(tone, cx));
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
            tone,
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

    fn tint(&mut self, tone: Option<Tone>, cx: &mut Context<Self>) {
        let Some(channel) = &mut self.channel else { return };
        channel.tone = tone;
        channel.button.update(cx, |button, cx| button.tint(tone, cx));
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
                .ripples(theme)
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
            .h(px(around(TABS, 16.0)))
            .flex()
            .overflow_x_scroll()
            .restrict_scroll_to_axis()
            .track_scroll(&self.scrolls[usize::from(is_pinned)])
            .bg(theme.background)
            .border_b_1()
            .border_color(theme.outline)
            .text_size(px(16.0))
            .font_weight(FontWeight::MEDIUM)
            .children(tabs)
    }

    // `width` is the page's, if the window is a large one.
    fn render_channel(
        &self,
        channel: &Channel,
        top: Pixels,
        width: Option<f32>,
        theme: &Theme,
        cx: &Context<Self>,
    ) -> Div {
        let picture = avatar(channel.avatar.clone(), PICTURE, theme);
        let name = div()
            .px(px(SIDE))
            .flex()
            .items_center()
            .justify_center()
            .gap(px(6.0))
            .child(
                div()
                    .min_w_0()
                    .line_clamp(2)
                    .text_ellipsis()
                    .text_center()
                    .text_size(px(NAME.0))
                    .line_height(px(NAME.1))
                    .font_weight(FontWeight::BOLD)
                    .child(channel.name.clone()),
            )
            .when(channel.is_verified, |name| name.child(Icon::Verified.view(16.0, theme.text_secondary)));
        let facts = [channel.handle.clone(), channel.numbers.clone()].into_iter().flatten();
        let facts = facts.map(|fact| {
            let line = div().min_w_0();
            if are_large() { line.text_center().child(fact) } else { line.truncate().child(fact) }
        });
        let facts = facts.collect::<Vec<_>>();
        let facts = div()
            .px(px(SIDE))
            .pt_1()
            .flex()
            .justify_center()
            .gap_x_2()
            .when(are_large(), Styled::flex_wrap)
            .children(facts);
        let about = div()
            .id("about")
            .role(Role::Button)
            .aria_label(text::channel::ABOUT_LABEL.get())
            .mx(px(SIDE))
            .my_1()
            .px_2()
            .py_1()
            .rounded(px(8.0))
            .flex()
            .flex_col()
            .items_center()
            .text_center()
            .text_color(theme.text_secondary)
            .ripples(theme)
            .on_click(cx.listener(|_, _, _, cx| cx.emit(HeaderEvent::About)))
            .when(width.is_some(), |about| about.max_w(px(READ)))
            .child(div().w_full().line_clamp(2).text_ellipsis().child(channel.summary.clone()))
            .child(div().text_color(theme.text).font_weight(FontWeight::MEDIUM).child(word(Word::MoreInList, cx)));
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
            div()
                .px(px(SIDE))
                .pb_2()
                .flex()
                .justify_center()
                .when(are_large(), Styled::flex_wrap)
                .child(link)
                .children(more)
        });
        let banner = channel.banner.clone().map(|banner| img(banner).on_image(on_tone(channel.tone, Self::tint, cx)));
        div()
            .w_full()
            .text_size(px(LETTERS))
            .line_height(px(LETTERS_LINE))
            .when(width.is_some(), |page| page.flex().flex_col().items_center())
            .child(render_banner(banner, picture, top, width, theme))
            .child(name)
            .child(facts.text_color(theme.text_secondary))
            .child(about)
            .children(link)
            .child(
                div()
                    .when(width.is_some(), |place| place.w(px(BUTTON)))
                    .px(px(SIDE))
                    .pt_1()
                    .pb_2()
                    .child(channel.button.clone()),
            )
    }
}

// With the channel's picture halfway over its lower edge. Without one, there's only room for the buttons on top.
fn render_banner(banner: Option<Img>, picture: Div, top: Pixels, width: Option<f32>, theme: &Theme) -> Div {
    let tall = width.map_or(BANNER, |width| (width * BANNER_SHAPE).clamp(BANNER, MOST_BANNER));
    let height = if banner.is_some() { px(tall) } else { top + px(PICTURE / 2.0) };
    let clear = Hsla::from(theme.background).opacity(0.0);
    let fade = linear_gradient(180.0, linear_color_stop(clear, 0.0), linear_color_stop(theme.background, 1.0));
    let banner = banner.map(|banner| {
        let shade = linear_gradient(180.0, linear_color_stop(black(0.5), 0.0), linear_color_stop(black(0.0), 1.0));
        div()
            .absolute()
            .top_0()
            .left_0()
            .w_full()
            .h(height)
            .overflow_hidden()
            .child(banner.id("banner").size_full().object_fit(ObjectFit::Cover).fade_in(PICTURE_FADES))
            .child(div().absolute().top_0().left_0().w_full().h(top).bg(shade))
            .child(div().absolute().bottom_0().left_0().w_full().h(px(FADES)).bg(fade))
    });
    let rim = div().rounded_full().p(px(RIM)).bg(theme.background).child(picture);
    div().relative().w_full().h(height + px(PICTURE / 2.0 + RIM + 6.0)).children(banner).child(
        div().absolute().top(height - px(PICTURE / 2.0 + RIM)).left_0().w_full().flex().justify_center().child(rim),
    )
}

fn params_of(kind: &TabKind) -> Option<String> {
    match kind {
        TabKind::Page(params) => Some(params.clone()),
        TabKind::Website => None,
    }
}

// Where everything will be, while it loads.
fn waiting(top: Pixels, theme: &Theme) -> Div {
    let bar = |width: f32| div().h(px(14.0)).w(px(width)).rounded(px(4.0)).bg(theme.chip);
    let words =
        div().flex().flex_col().items_center().gap_3().pb_4().child(bar(160.0)).child(bar(220.0)).child(bar(260.0));
    div().w_full().child(render_banner(None, avatar(None, PICTURE, theme), top, None, theme)).child(words)
}

impl Render for ChannelHeader {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.global::<Theme>();
        let top = window.insets().safe_area.top + px(TOP_BAR);
        let above = match &self.channel {
            Some(channel) => {
                let width = is_large(window).then(|| page_width(window));
                self.render_channel(channel, top, width, theme, cx)
            }
            None => waiting(top, theme),
        };
        let tabs_top = self.tabs_top.clone();
        let measure = canvas(move |bounds, _, _| tabs_top.set(bounds.size.height - top), |_, (), _, _| {});
        div()
            .w_full()
            .child(above.relative().child(measure.absolute().inset_0()))
            .child(self.render_tabs(false, theme, cx))
    }
}

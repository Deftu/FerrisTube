use std::rc::Rc;

use ferristube_innertube::{CardSize, Explore, ExplorePage, Topic};
use gpui::prelude::*;
use gpui::{
    AnyElement, Context, Div, Entity, EventEmitter, FontWeight, ImageSource, ObjectFit, SharedString, Stateful,
    Subscription, Window, div, img, px,
};

use super::promos::Promos;
use crate::browser::open_in_browser;
use crate::buttons::pill;
use crate::cards::{avatar, hides_counts};
use crate::feed_view::{MARGIN, small_width};
use crate::fonts::Headline;
use crate::form::focusable;
use crate::guide::page_width;
use crate::icons::Icon;
use crate::navigation::{PageEvent, Place};
use crate::placeholder::{bar, circle};
use crate::subscribe_button::{SubscribeButton, SubscribeEvent};
use crate::theme::Theme;

const PICTURE: f32 = 72.0;
const LARGE_PICTURE: f32 = 80.0;
const BOX_ART: [f32; 2] = [96.0, 132.0];
const BANNER_ASPECT: f32 = 1060.0 / 175.0;
const TABS: f32 = 46.0;
const MIN_TAB: f32 = 48.0;
const TAB_GAP: f32 = 24.0;
// Where the website changes to the sizes for a small window.
const LARGE_FROM: f32 = 792.0;
const MEMBERSHIPS: &str = "https://www.youtube.com/paid_memberships";

// Scrolls along above an Explore page: its name, its promotions and its tabs.
pub struct ExploreHeader {
    topic: Option<Topic>,
    content: Option<Around>,
}

// What stays the same from tab to tab.
#[derive(Clone)]
pub struct Around {
    facts: Rc<Facts>,
    subscribe: Option<Entity<SubscribeButton>>,
    promos: Option<Entity<Promos>>,
    selected: usize,
    _subscriptions: Rc<Vec<Subscription>>,
}

struct Facts {
    title: Option<SharedString>,
    picture: Option<ImageSource>,
    is_box_art: bool,
    banner: Option<ImageSource>,
    details: Option<SharedString>,
    leads_with_promos: bool,
    tabs: Vec<Tab>,
    // Whether the shelves below don't grow with the window.
    is_dense: bool,
}

struct Tab {
    name: SharedString,
    page: ExplorePage,
}

impl EventEmitter<PageEvent> for ExploreHeader {}

impl ExploreHeader {
    pub fn new(topic: Option<Topic>, around: Option<Around>, cx: &mut Context<Self>) -> Self {
        let content = around.map(|around| {
            let subscriptions = listen(around.subscribe.as_ref(), around.promos.as_ref(), cx);
            Around { _subscriptions: subscriptions, ..around }
        });
        Self { topic, content }
    }

    pub fn set(&mut self, explore: Explore, is_dense: bool, cx: &mut Context<Self>) {
        let title = explore.title.map(SharedString::from);
        let subscribe = explore.channel.map(|channel| {
            let button = cx.new(SubscribeButton::new);
            let name = title.clone().unwrap_or_default();
            button.update(cx, |button, cx| {
                button.set(channel.id.into(), name, channel.is_subscribed, channel.bell, cx);
            });
            button
        });
        // The ones that are already there go on.
        let known = self.content.as_ref().and_then(|content| content.promos.clone());
        let promos = match known.filter(|known| known.read(cx).are(&explore.promos)) {
            Some(known) => Some(known),
            None if explore.promos.is_empty() => None,
            None => Some(cx.new(|_| Promos::new(explore.promos, explore.leads_with_promos))),
        };
        let subscriptions = listen(subscribe.as_ref(), promos.as_ref(), cx);
        self.content = Some(Around {
            subscribe,
            promos,
            selected: explore.tabs.iter().position(|tab| tab.is_selected).unwrap_or_default(),
            facts: Rc::new(Facts {
                title,
                picture: explore.picture.map(Into::into),
                is_box_art: explore.is_box_art,
                banner: explore.banner.map(Into::into),
                details: explore.details.map(Into::into),
                leads_with_promos: explore.leads_with_promos,
                tabs: explore.tabs.into_iter().map(|tab| Tab { name: tab.name.into(), page: tab.page }).collect(),
                is_dense,
            }),
            _subscriptions: subscriptions,
        });
        cx.notify();
    }

    pub fn title(&self) -> Option<&str> {
        let title = self.content.as_ref().and_then(|content| content.facts.title.as_deref());
        title.or_else(|| (self.topic == Some(Topic::Memberships)).then_some("Memberships"))
    }

    // Whether the page is the tab that is open here.
    pub fn is_at(&self, page: &ExplorePage) -> bool {
        self.content
            .as_ref()
            .is_some_and(|content| content.facts.tabs.get(content.selected).is_some_and(|tab| tab.page == *page))
    }

    // This header with the page's tab selected, if it's one of them.
    pub fn beside(&self, page: &ExplorePage) -> Option<Around> {
        let content = self.content.as_ref()?;
        let selected = content.facts.tabs.iter().position(|tab| tab.page == *page)?;
        Some(Around { selected, ..content.clone() })
    }

    fn render_title(&self, facts: &Facts, theme: &Theme, cx: &Context<Self>) -> Div {
        let picture = facts.picture.as_ref().map(|picture| {
            if facts.is_box_art {
                let [width, height] = BOX_ART;
                let picture =
                    img(picture.clone()).size_full().aspect_ratio(width / height).object_fit(ObjectFit::Cover);
                div().flex_none().w(px(width)).h(px(height)).child(picture.rounded(px(8.0)))
            } else {
                avatar(Some(picture), PICTURE, theme)
            }
        });
        let details = facts.details.clone().filter(|_| !hides_counts(cx));
        let title = div()
            .min_w_0()
            .child(
                div()
                    .headline()
                    .truncate()
                    .text_size(px(36.0))
                    .line_height(px(50.0))
                    .children(self.title().map(|title| SharedString::from(title.to_owned()))),
            )
            .children(details.map(|details| {
                div()
                    .truncate()
                    .text_size(px(14.0))
                    .line_height(px(20.0))
                    .text_color(theme.text_secondary)
                    .child(details)
            }));
        let manage = (self.topic == Some(Topic::Memberships)).then(|| {
            pill("manage", theme)
                .child("Manage")
                .child(Icon::External.view(20.0, theme.text))
                .on_click(|_, _, cx| open_in_browser(MEMBERSHIPS, cx))
        });
        div().flex().items_center().gap_4().children(picture).child(title.flex_1()).children(manage)
    }

    fn render_tabs(content: &Around, theme: &Theme, cx: &Context<Self>) -> Div {
        let tabs = content.facts.tabs.iter().enumerate();
        let tabs = tabs.map(|(index, tab)| render_tab(index, tab, index == content.selected, theme, cx));
        div().flex().gap(px(TAB_GAP)).h(px(TABS)).overflow_hidden().children(tabs)
    }

    // The bar with the channel that a page belongs to.
    fn render_channel(content: &Around, is_large: bool, theme: &Theme, cx: &Context<Self>) -> Div {
        let facts = &content.facts;
        let details = facts.details.clone().filter(|_| !hides_counts(cx));
        let name = div()
            .flex_1()
            .min_w_0()
            .child(div().headline().truncate().text_size(px(24.0)).line_height(px(34.0)).children(facts.title.clone()))
            .children(details.map(|details| {
                div()
                    .truncate()
                    .text_size(px(14.0))
                    .line_height(px(20.0))
                    .text_color(theme.text_secondary)
                    .child(details)
            }));
        let size = if is_large { LARGE_PICTURE } else { PICTURE };
        div()
            .w_full()
            .bg(theme.chip)
            .px(px(MARGIN))
            .pt_4()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(if is_large { 24.0 } else { 16.0 }))
                    .pb_4()
                    .child(avatar(facts.picture.as_ref(), size, theme))
                    .child(name)
                    .children(content.subscribe.clone()),
            )
            .when(facts.tabs.len() > 1, |bar| bar.pb(px(2.0)).child(Self::render_tabs(content, theme, cx)))
    }
}

fn listen(
    subscribe: Option<&Entity<SubscribeButton>>,
    promos: Option<&Entity<Promos>>,
    cx: &mut Context<ExploreHeader>,
) -> Rc<Vec<Subscription>> {
    let subscribe = subscribe.map(|button| {
        cx.subscribe(button, |_, _, event, cx| {
            if let SubscribeEvent::Page(event) = event {
                cx.emit(event.clone());
            }
        })
    });
    let promos = promos.map(|promos| cx.subscribe(promos, |_, _, event: &PageEvent, cx| cx.emit(event.clone())));
    Rc::new(subscribe.into_iter().chain(promos).collect())
}

fn render_tab(index: usize, tab: &Tab, is_selected: bool, theme: &Theme, cx: &Context<ExploreHeader>) -> Stateful<Div> {
    let (hover, line) = (theme.text, theme.text_secondary);
    let page = tab.page.clone();
    focusable(("explore-tab", index), theme)
        .group("tab")
        .relative()
        .h(px(TABS))
        .flex()
        .items_center()
        .justify_center()
        .min_w(px(MIN_TAB))
        .border_0()
        .focus_visible(move |style| style.border_b_2().border_color(line))
        .text_size(px(16.0))
        .font_weight(FontWeight::MEDIUM)
        .when(!is_selected, |tab| tab.text_color(theme.text_secondary))
        .hover(move |style| style.text_color(hover))
        .child(tab.name.clone())
        .child(
            div()
                .absolute()
                .bottom_0()
                .left_0()
                .right_0()
                .h(px(2.0))
                .when(is_selected, |underline| underline.bg(theme.text))
                .when(!is_selected, |underline| underline.group_hover("tab", move |style| style.bg(line))),
        )
        .when(!is_selected, |tab| {
            tab.on_click(cx.listener(move |_, _, _, cx| cx.emit(PageEvent::Go(Place::Explore(page.clone())))))
        })
}

fn render_banner(banner: ImageSource, width: f32, theme: &Theme) -> AnyElement {
    let picture = img(banner).size_full().aspect_ratio(BANNER_ASPECT).rounded(px(12.0)).object_fit(ObjectFit::Cover);
    div()
        .mb_4()
        .w_full()
        .h(px(width / BANNER_ASPECT))
        .rounded(px(12.0))
        .bg(theme.chip)
        .child(picture)
        .into_any_element()
}

impl Render for ExploreHeader {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.global::<Theme>();
        let page = page_width(window, cx);
        let header = div().w_full();
        let Some(content) = &self.content else {
            return header.child(match self.title() {
                Some(title) => div().p_6().headline().text_size(px(36.0)).line_height(px(50.0)).child(title.to_owned()),
                None => {
                    let line = div().flex().items_center().gap_4().px(px(MARGIN)).pt_6().child(circle(PICTURE, theme));
                    line.child(bar(0.3, 34.0, 50.0, theme))
                }
            });
        };
        let facts = &content.facts;
        if facts.leads_with_promos {
            return header.children(content.promos.clone()).child(Self::render_channel(
                content,
                page >= LARGE_FROM,
                theme,
                cx,
            ));
        }
        let has_tabs = facts.tabs.len() > 1;
        let is_dense = facts.is_dense || has_tabs && !facts.is_box_art;
        let width = if is_dense { small_width(page, CardSize::Dense) } else { page - 2.0 * MARGIN };
        let is_low = facts.is_dense || has_tabs || facts.picture.is_none();
        let center = || div().w(px(width)).mx_auto();
        header
            .when(is_low, |header| header.pt_6())
            .children(facts.banner.clone().map(|banner| center().child(render_banner(banner, width, theme))))
            .child(center().child(self.render_title(facts, theme, cx)))
            .when(facts.is_dense && facts.picture.is_some(), Styled::pb_4)
            .children(content.promos.clone().map(|promos| center().pt_12().pb_2().child(promos)))
            .when(has_tabs, |header| {
                let tabs = center().child(Self::render_tabs(content, theme, cx));
                header.child(div().pt(px(5.0)).w_full().border_b_1().border_color(theme.outline).child(tabs))
            })
    }
}

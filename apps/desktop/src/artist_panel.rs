use ferristube_innertube::{Artist, ArtistColors, ArtistIcon, ArtistLink};
use ferristube_tidy::Part;
use gpui::prelude::*;
use gpui::{
    App, Context, Div, Entity, EventEmitter, ImageSource, MouseButton, MouseDownEvent, ObjectFit, Rgba, SharedString,
    Stateful, Subscription, TextSpot, Window, div, img, linear_color_stop, linear_gradient, px, rgba,
};

use crate::browser::open_in_browser;
use crate::buttons::{BUTTON_ICON, outlined};
use crate::card_list::{CardList, Sieve};
use crate::card_margin::Margin;
use crate::cards::{CardView, VIDEO_ASPECT, avatar, compact_card, hides_counts};
use crate::context_menu::ContextMenu;
use crate::extensions::hides;
use crate::find::{Texts, tell_card};
use crate::fonts::Headline;
use crate::icons::Icon;
use crate::navigation::{PageEvent, Place};
use crate::streamer::channel_label;
use crate::strip::{ARROW, Strip};
use crate::subscribe_button::{SubscribeButton, SubscribeEvent};
use crate::theme::Theme;

const RADIUS: f32 = 24.0;
const PADDING: f32 = 24.0;
const HEADER: f32 = 156.0;
const AVATAR: f32 = 120.0;
const SMALL_AVATAR: f32 = 72.0;
const LARGE_FROM: f32 = 640.0;
const BACKDROP_ASPECT: f32 = 576.0 / 156.0;
const BACKDROP_OPACITY: f32 = 0.6;
const CARD_GAP: f32 = 16.0;
const MIN_CARD: f32 = 280.0;
const GREY: ArtistColors = ArtistColors { top: 0xff3d3d3d, bottom: 0xff0f0f0f, text: 0xfff1f1f1, outline: 0x3ff1f1f1 };

pub const ARTIST: &str = "artist";
pub const ARTIST_CARD: &str = "artist-card";

pub struct ArtistPanel {
    id: SharedString,
    name: SharedString,
    facts: Option<SharedString>,
    avatar: Option<ImageSource>,
    backdrop: Option<ImageSource>,
    is_verified: bool,
    links: Vec<Link>,
    cards: CardList,
    strip: Strip,
    subscribe: Entity<SubscribeButton>,
    // The app's, in the panel's own colours.
    theme: Theme,
    bottom: Rgba,
    pub width: f32,
    // Its number among the results.
    pub place: usize,
    _subscribe: Subscription,
}

struct Link {
    label: SharedString,
    icon: Option<Icon>,
    url: SharedString,
}

impl EventEmitter<PageEvent> for ArtistPanel {}

impl ArtistPanel {
    pub fn new(artist: Artist, sieve: &Sieve, cx: &mut Context<Self>) -> Self {
        let colors = artist.colors.unwrap_or(GREY);
        let [top, bottom, text, outline] = [colors.top, colors.bottom, colors.text, colors.outline].map(argb);
        let theme = Theme {
            background: top,
            text: rgba(0xffffffff),
            text_secondary: rgba(0xffffffcc),
            chip: rgba(0xffffff1a),
            chip_hover: rgba(0xffffff33),
            outline,
            menu: top,
            inverse: text,
            inverse_text: bottom,
            ..cx.global::<Theme>().clone()
        };
        let (id, name) = (SharedString::from(artist.id), SharedString::from(artist.name));
        let subscribe = cx.new(SubscribeButton::new);
        subscribe.update(cx, |button, cx| {
            button.tint(theme.clone());
            button.set(id.clone(), name.clone(), artist.is_subscribed, artist.bell, cx);
        });
        let events = cx.subscribe(&subscribe, |_, _, event, cx| {
            if let SubscribeEvent::Page(event) = event {
                cx.emit(event.clone());
            }
        });
        let mut cards = CardList::default();
        cards.extend(artist.cards.into_iter().map(CardView::public), Some(sieve), false);
        Self {
            id,
            name,
            facts: artist.facts.map(Into::into),
            avatar: artist.avatar.map(Into::into),
            backdrop: artist.backdrop.map(Into::into),
            is_verified: artist.is_verified,
            links: artist.links.into_iter().map(Into::into).collect(),
            cards,
            strip: Strip::default(),
            subscribe,
            theme,
            bottom,
            width: 0.0,
            place: 0,
            _subscribe: events,
        }
    }

    pub fn sift(&mut self, sieve: &Sieve) {
        self.cards.sift(Some(sieve), false);
    }

    pub fn tell(&self, place: usize, texts: &mut Texts, cx: &App) {
        texts.add(ARTIST, place as u64, &channel_label(&self.name, Some(&self.id), cx));
        for (index, card) in self.cards.iter().enumerate() {
            tell_card(card, card_spot(place, index), texts, cx);
        }
    }

    // Slides the line to the card.
    pub fn reveal_card(&self, index: usize) {
        let (_, card_width) = self.card_size();
        let start = (card_width + CARD_GAP) * index as f32;
        self.strip.reveal(start, start + card_width);
    }

    // The room for the line, and the width of a card in it.
    fn card_size(&self) -> (f32, f32) {
        let room = self.width - 2.0 * PADDING;
        let columns = ((room + CARD_GAP) / (MIN_CARD + CARD_GAP)).floor().max(1.0);
        (room, (room - CARD_GAP * (columns - 1.0)) / columns)
    }
}

impl Render for ArtistPanel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (width, theme) = (self.width, &self.theme);
        let fade = |angle, from: Rgba, to: Rgba| {
            linear_gradient(angle, linear_color_stop(from, 0.0), linear_color_stop(to, 1.0))
        };
        let clear = Rgba { a: 0.0, ..theme.background };
        let backdrop = self.backdrop.clone().map(|picture| {
            div()
                .absolute()
                .top_0()
                .right_0()
                .w(px((HEADER * BACKDROP_ASPECT).min(width)))
                .h(px(HEADER))
                .child(
                    img(picture)
                        .size_full()
                        .object_fit(ObjectFit::Cover)
                        .rounded_tr(px(RADIUS))
                        .opacity(BACKDROP_OPACITY),
                )
                .child(div().absolute().inset_0().bg(fade(90.0, theme.background, clear)))
                .child(div().absolute().inset_0().bg(fade(180.0, clear, theme.background)))
        });
        let shade = div().absolute().top(px(HEADER)).left_0().right_0().bottom_0().rounded_b(px(RADIUS)).bg(fade(
            180.0,
            theme.background,
            self.bottom,
        ));
        div()
            .relative()
            .w(px(width))
            .rounded(px(RADIUS))
            .bg(theme.background)
            .text_color(theme.text)
            .pb(px(PADDING))
            .children(backdrop)
            .child(shade)
            .child(self.render_header(width, cx))
            .when(!self.cards.is_empty(), |panel| panel.child(self.render_cards(window, cx)))
    }
}

impl ArtistPanel {
    fn render_header(&self, width: f32, cx: &Context<Self>) -> Div {
        let theme = &self.theme;
        let is_large = width >= LARGE_FROM;
        let go = |id: &'static str| {
            let place = Place::channel(&*self.id);
            div()
                .id(id)
                .cursor_pointer()
                .on_click(cx.listener(move |_, _, _, cx| cx.emit(PageEvent::Go(place.clone()))))
                .on_mouse_down(
                    MouseButton::Right,
                    cx.listener(|this, event: &MouseDownEvent, _, cx| {
                        cx.stop_propagation();
                        cx.emit(PageEvent::Menu(ContextMenu::channel(event.position, &this.id)));
                    }),
                )
        };
        let picture = avatar(self.avatar.as_ref(), if is_large { AVATAR } else { SMALL_AVATAR }, theme);
        let name = go("artist-name")
            .text_spot(TextSpot { part: ARTIST, row: self.place as u64 })
            .flex()
            .max_w_full()
            .items_center()
            .gap_2()
            .text_size(px(if is_large { 36.0 } else { 24.0 }))
            .line_height(px(if is_large { 50.0 } else { 32.0 }))
            .headline()
            .child(div().min_w_0().truncate().child(self.name.clone()))
            .when(self.is_verified, |name| name.child(Icon::Verified.view(24.0, theme.text)));
        let facts = self
            .facts
            .clone()
            .filter(|_| !hides_counts(cx))
            .map(|facts| div().max_w_full().truncate().pt(px(1.0)).text_color(theme.text_secondary).child(facts));
        let links = self.links.iter().enumerate().map(|(index, link)| self.render_link(index, link, cx));
        div()
            .relative()
            .min_h(px(HEADER))
            .px(px(PADDING))
            .pt(px(16.0))
            .pb_3()
            .flex()
            .items_start()
            .gap_4()
            .when(!hides(Part::ChannelPictures, cx), |row| {
                row.child(go("artist-picture").flex_none().pt(px(6.0)).child(picture))
            })
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .items_start()
                    .text_size(px(14.0))
                    .line_height(px(20.0))
                    .child(name)
                    .children(facts)
                    .child(div().pt(px(13.0)).flex().flex_wrap().gap_2().child(self.subscribe.clone()).children(links)),
            )
    }

    fn render_link(&self, index: usize, link: &Link, cx: &Context<Self>) -> Stateful<Div> {
        let theme = &self.theme;
        let url = link.url.clone();
        outlined(("artist-link", index), theme)
            .text_color(theme.inverse)
            .children(link.icon.map(|icon| icon.view(BUTTON_ICON, theme.inverse)))
            .child(link.label.clone())
            .on_click(cx.listener(move |_, _, _, cx| match Place::at(&url) {
                Some(place) => cx.emit(PageEvent::Go(place)),
                None => open_in_browser(&url, cx),
            }))
    }

    fn render_cards(&self, window: &Window, cx: &Context<Self>) -> Div {
        let (room, card_width) = self.card_size();
        let margin = Margin::in_grid(CARD_GAP);
        let cards = self.cards.iter().enumerate().map(|(index, card)| {
            compact_card(index, card, card_width, margin, &self.theme, cx).text_spot(card_spot(self.place, index))
        });
        let line = div().gap(px(CARD_GAP)).children(cards);
        let size = [room, room + CARD_GAP, (card_width / VIDEO_ASPECT - ARROW) / 2.0];
        div().relative().px(px(PADDING)).pt_3().child(self.strip.view_in(
            "artist-cards",
            line,
            size,
            margin.around,
            window,
            &self.theme,
        ))
    }
}

impl From<ArtistLink> for Link {
    fn from(link: ArtistLink) -> Self {
        let icon = link.icon.map(|icon| match icon {
            ArtistIcon::Mix => Icon::Live,
            ArtistIcon::Music => Icon::PlayCircle,
        });
        Self { label: link.label.into(), icon, url: link.url.into() }
    }
}

fn card_spot(place: usize, index: usize) -> TextSpot {
    TextSpot { part: ARTIST_CARD, row: (place as u64) << 32 | index as u64 }
}

fn argb(color: u32) -> Rgba {
    rgba(color.rotate_left(8))
}

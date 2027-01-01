use ferristube_backend::{Word, word};
use ferristube_innertube::EndTarget;
use gpui::prelude::*;
use gpui::{
    AnyElement, Bounds, BoxShadow, ClickEvent, Context, Div, FontWeight, HoverListenerMode, MouseButton, ObjectFit,
    Pixels, Point, SharedString, Stateful, Window, div, img, linear_color_stop, linear_gradient, point, px, rgb, size,
};

use super::end_card_size::{CardSize, Type};
use super::end_screen::{EndCard, EndScreen, Subscribe};
use super::text_shadow::{BELOW, shadowed};
use super::view::{PlayerView, fit};
use crate::icons::Icon;
use crate::theme::{black, white};

const DIM: f32 = 0.25;
const BORDER: f32 = 0.4;
const TITLE: u32 = 0x333333;
const GREY: u32 = 0x767676;
const LINE: u32 = 0xebebeb;
const LINK: u32 = 0x167ac6;
const BUTTON: u32 = 0x0f0f0f;
const LARGE_ROUND_FROM: f32 = 250.0;
const MEDIUM_ROUND_FROM: f32 = 150.0;
const HIDE_INSET: f32 = 12.0;
const HIDE_INSET_FULLSCREEN: f32 = 72.0;

struct Area {
    left: f32,
    top: f32,
    width: f32,
    height: f32,
}

impl EndCard {
    fn place(&self, width: f32, height: f32) -> Area {
        let (left, top, width, height) = self.element.bounds(width, height);
        Area { left, top, width, height }
    }

    fn is_channel(&self) -> bool {
        matches!(self.element.target, EndTarget::Channel { .. })
    }

    fn has_panel(&self) -> bool {
        self.is_channel() || matches!(self.element.target, EndTarget::Link(_))
    }
}

impl EndScreen {
    // One bit of `due` for each card. `frame` is what they were placed on.
    pub fn areas(&self, due: u32, frame: Bounds<Pixels>) -> impl Iterator<Item = Bounds<Pixels>> {
        let cards = self.cards.iter().enumerate();
        let shown = cards.filter(move |(index, _)| !self.is_hidden && due & 1 << index != 0);
        shown.map(move |(_, card)| {
            let Area { left, top, width, height } =
                card.place(f32::from(frame.size.width), f32::from(frame.size.height));
            Bounds::new(frame.origin + point(px(left), px(top)), size(px(width), px(height)))
        })
    }
}

impl Area {
    fn round(&self) -> f32 {
        match self.width {
            width if width >= LARGE_ROUND_FROM => 12.0,
            width if width >= MEDIUM_ROUND_FROM => 8.0,
            _ => 4.0,
        }
    }
}

fn shadow(opacity: f32) -> Vec<BoxShadow> {
    vec![BoxShadow::new(px(0.0), px(0.0), black(opacity)).blur_radius(px(4.0))]
}

impl PlayerView {
    pub(super) fn render_end_cards(&self, radius: Pixels, window: &Window, cx: &Context<Self>) -> Option<Div> {
        let screen = &self.end_screen;
        let button = screen.button.value();
        let is_shown = |card: &EndCard| card.shown.value() > 0.0;
        if button == 0.0 && !screen.cards.iter().any(is_shown) {
            return None;
        }
        // They were placed on a player of this shape, whatever shape the video has.
        let frame = fit(Bounds::new(Point::default(), self.area), 16, 9);
        let (width, height) = (f32::from(frame.size.width), f32::from(frame.size.height));
        let size = CardSize::at(width);
        let dim = screen.cards.iter().map(|card| card.hovered.value()).fold(0.0, f32::max);
        let shown = screen.cards.iter().enumerate().filter(|(_, card)| is_shown(card));
        // The panel of a card lies over the other cards.
        let (above, below): (Vec<_>, Vec<_>) = shown.partition(|(_, card)| card.hovered.value() > 0.0);
        let cards = below.into_iter().chain(above).flat_map(|(index, card)| {
            let place = card.place(width, height);
            let has_panel = card.has_panel() && card.hovered.value() > 0.0;
            let panel = has_panel.then(|| self.render_panel(index, card, &place, (width, height), size, cx));
            let card = Self::render_end_card(index, card, &place, size, dim, cx).into_any_element();
            panel.map(IntoElement::into_any_element).into_iter().chain([card])
        });
        let cards: Vec<AnyElement> = cards.collect();
        Some(
            div()
                .absolute()
                .inset_0()
                .child(div().absolute().inset_0().rounded(radius).bg(black(DIM * dim)))
                .child(
                    div()
                        .absolute()
                        .left(frame.origin.x)
                        .top(frame.origin.y)
                        .w(px(width))
                        .h(px(height))
                        .children(cards),
                )
                .child(self.render_hide_button(button, window, cx)),
        )
    }

    fn render_hide_button(&self, opacity: f32, window: &Window, cx: &Context<Self>) -> Stateful<Div> {
        let label = if self.end_screen.is_hidden { "Show" } else { "Hide" };
        let top = if window.is_fullscreen() { HIDE_INSET_FULLSCREEN.max(self.below_corner()) } else { HIDE_INSET };
        div()
            .id("hide-end-cards")
            .absolute()
            .top(px(top))
            .right(px(HIDE_INSET))
            .h(px(32.0))
            .px_3()
            .flex()
            .items_center()
            .rounded_full()
            .bg(black(0.6))
            .hover(|style| style.bg(black(0.8)))
            .opacity(opacity)
            .text_size(px(13.0))
            .font_weight(FontWeight::MEDIUM)
            .cursor_pointer()
            .child(label)
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(cx.listener(|this, _, _, cx| {
                cx.stop_propagation();
                this.end_screen.is_hidden = !this.end_screen.is_hidden;
                cx.notify();
            }))
    }

    fn render_end_card(
        index: usize,
        card: &EndCard,
        place: &Area,
        size: &CardSize,
        dim: f32,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let hovered = card.hovered.value();
        let has_panel = card.has_panel();
        let radius = match card.element.target {
            EndTarget::Channel { .. } => place.width / 2.0,
            EndTarget::Link(_) => 0.0,
            _ => place.round(),
        };
        let border = if has_panel { 0.0 } else { 1.0 };
        let inner = px(radius - border);
        let (name, picture) = card.look(cx);
        let picture = picture.map(|source| {
            img(source).size_full().aspect_ratio(card.element.aspect_ratio).rounded(inner).object_fit(ObjectFit::Cover)
        });
        let shade = linear_gradient(180.0, linear_color_stop(black(0.8), 0.0), linear_color_stop(black(0.0), 1.0));
        let title = (!has_panel).then(|| {
            div()
                .absolute()
                .left(px(size.title_side))
                .top(px(size.title_top))
                .when(size.title_lines == 1, |title| title.w(px(place.width * 0.85)))
                .when(size.title_lines > 1, |title| title.right(px(size.title_side)))
                .font_weight(FontWeight::MEDIUM)
                .child(shadowed(BELOW, 0.4, || {
                    size.title.set(div()).line_clamp(size.title_lines).text_ellipsis().child(name.clone())
                }))
        });
        let small = Type { size: size.text, line: size.text * 1.3 };
        let length = card.length.clone().map(|length| {
            small
                .set(div())
                .absolute()
                .right(px(size.length_inset))
                .bottom(px(size.length_inset))
                .px(px(6.0))
                .py(px(4.0))
                .rounded(px(2.0))
                .bg(black(0.8))
                .text_color(white(0.8))
                .child(length)
        });
        let is_playlist = matches!(card.element.target, EndTarget::Playlist { .. });
        let count = card.details.clone().filter(|_| is_playlist).map(|count| {
            div()
                .absolute()
                .left_0()
                .right_0()
                .bottom_0()
                .h(px(size.count_height))
                .rounded_b(inner)
                .bg(black(0.75))
                .child(
                    div()
                        .absolute()
                        .left(px(size.count_left))
                        .top(px(size.count_top))
                        .child(Icon::Playlist.view(size.count_height - 2.0 * size.count_top, white(1.0))),
                )
                .child(
                    div()
                        .pl(px(size.count_text))
                        .truncate()
                        .text_size(px(size.text))
                        .line_height(px(size.count_height))
                        .text_color(white(0.8))
                        .child(count),
                )
        });
        let icon = matches!(card.element.target, EndTarget::Link(_)).then(|| {
            div()
                .absolute()
                .right(px(size.icon_inset))
                .bottom(px(size.icon_inset))
                .size(px(size.icon))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(2.0))
                .bg(black(1.0))
                .opacity(1.0 - hovered)
                .child(Icon::External.view(size.glyph, white(1.0)))
        });
        div()
            .id(("end-card", index))
            .absolute()
            .left(px(place.left))
            .top(px(place.top))
            .w(px(place.width))
            .h(px(place.height))
            .rounded(px(radius))
            .bg(white(1.0))
            .shadow(shadow(0.5))
            .when(!has_panel, |card| {
                card.border_1().border_color(white(BORDER + (1.0 - BORDER) * hovered)).bg(black(1.0))
            })
            .opacity(card.shown.value())
            .cursor_pointer()
            .children(picture)
            .when(!has_panel, |card| {
                card.child(
                    div().absolute().left_0().right_0().top_0().h(px(place.height * 0.33)).rounded_t(inner).bg(shade),
                )
            })
            .children(title)
            .children(length)
            .children(count)
            .children(icon)
            .child(div().absolute().inset_0().rounded(inner).bg(black(DIM * (dim - hovered).max(0.0))))
            .hover_listener_mode(HoverListenerMode::InputModalityIndependent)
            .on_hover(cx.listener(move |this, is_hovered, _, cx| {
                this.hover_end_card(index, *is_hovered, cx, |hover| &mut hover.is_on_card);
            }))
            // Pressing it isn't a click on the video.
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(cx.listener(move |this, _, _, cx| {
                cx.stop_propagation();
                this.open_end_card(index, cx);
            }))
    }

    // Grows out from behind a channel or a link, to the side of the player that has room.
    fn render_panel(
        &self,
        index: usize,
        card: &EndCard,
        place: &Area,
        (width, height): (f32, f32),
        size: &CardSize,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let is_right = place.left + place.width / 2.0 < width / 2.0;
        let is_down = place.top + place.height / 2.0 < height / 2.0;
        let beside = place.width + size.near;
        let whole = beside + size.panel + size.far + 2.0 * size.spread;
        let (before, after) = if is_right { (beside, size.far) } else { (size.far, beside) };
        let left = if is_right { place.left - size.spread } else { place.left + place.width + size.spread - whole };
        div()
            .id("end-card-panel")
            .absolute()
            .left(px(left))
            .when(is_down, |panel| panel.top(px(place.top - size.spread)))
            .when(!is_down, |panel| panel.bottom(px(height - place.top - place.height - size.spread)))
            .w(px(whole))
            .min_h(px(place.height + 2.0 * size.spread))
            .py(px(size.spread))
            .pl(px(size.spread + before))
            .pr(px(size.spread + after))
            .flex()
            .flex_col()
            .justify_center()
            .rounded(px(place.round()))
            .bg(white(1.0))
            .shadow(shadow(1.0))
            .opacity(card.hovered.value())
            .hover_listener_mode(HoverListenerMode::InputModalityIndependent)
            .on_hover(cx.listener(move |this, is_hovered, _, cx| {
                this.hover_end_card(index, *is_hovered, cx, |hover| &mut hover.is_on_panel);
            }))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(|_, _, cx| cx.stop_propagation())
            .child(
                size.title
                    .set(div())
                    .id("end-card-name")
                    .line_clamp(2)
                    .text_ellipsis()
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(rgb(TITLE))
                    .cursor_pointer()
                    .child(card.label(cx))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        cx.stop_propagation();
                        this.open_end_card(index, cx);
                    })),
            )
            .map(|panel| match &card.element.target {
                EndTarget::Channel { id, can_subscribe, is_subscribed } => {
                    let known = self.facts.subscription.as_ref().filter(|(known, _)| known == id);
                    let is_subscribed = known.map_or(*is_subscribed, |(_, is_subscribed)| *is_subscribed);
                    panel
                        .when(*can_subscribe, |panel| panel.child(Self::render_subscribe(id, is_subscribed, cx)))
                        .when(!card.is_hidden(cx), |panel| {
                            panel.children(Self::describe_channel(card, known.is_some(), size))
                        })
                }
                _ => panel.children(Self::describe_link(index, card, size, cx).into_iter().flatten()),
            })
    }

    fn render_subscribe(id: &str, is_subscribed: bool, cx: &Context<Self>) -> Div {
        let channel = SharedString::from(id.to_owned());
        let label = word(if is_subscribed { Word::Subscribed } else { Word::Subscribe }, cx);
        div().mt_1().flex().child(
            div()
                .id("end-card-subscribe")
                .h(px(32.0))
                .px_3()
                .flex()
                .items_center()
                .rounded_full()
                .when(is_subscribed, |button| {
                    button.bg(black(0.05)).text_color(rgb(BUTTON)).hover(|style| style.bg(black(0.1)))
                })
                .when(!is_subscribed, |button| {
                    button.bg(rgb(BUTTON)).text_color(white(1.0)).hover(|style| style.bg(black(0.8)))
                })
                .text_size(px(12.0))
                .font_weight(FontWeight::MEDIUM)
                .cursor_pointer()
                .child(label)
                .on_click(cx.listener(move |_, _: &ClickEvent, _, cx| {
                    cx.stop_propagation();
                    cx.emit(Subscribe { channel: channel.clone(), is_wanted: !is_subscribed });
                })),
        )
    }

    // The website leaves this out for the video's own channel in small players.
    fn describe_channel(card: &EndCard, is_own: bool, size: &CardSize) -> Option<Div> {
        let details = card.details.clone()?;
        let text = |kind: Type| kind.set(div()).line_clamp(3).text_ellipsis().text_color(rgb(GREY)).child(details);
        if !is_own {
            return Some(text(size.details).mt_1());
        }
        let (kind, gap) = match size.text {
            text if text >= 28.0 => (size.details, 18.0),
            text if text >= 18.0 => (size.details, 12.0),
            text if text >= 14.0 => (Type { size: 12.0, line: 14.0 }, 8.0),
            _ => return None,
        };
        Some(div().mt(px(gap)).pt(px(gap)).border_t_1().border_color(rgb(LINE)).child(text(kind)))
    }

    fn describe_link(index: usize, card: &EndCard, size: &CardSize, cx: &Context<Self>) -> [Option<AnyElement>; 2] {
        let kind = Type { size: size.text, line: size.text * 1.3 };
        let details = card.details.clone().map(|details| {
            kind.set(div()).mt_1().line_clamp(3).text_ellipsis().text_color(rgb(GREY)).child(details).into_any_element()
        });
        let button = card.button.clone().map(|label| {
            div()
                .id("end-card-link")
                .mt_1()
                .truncate()
                .text_size(px(size.link))
                .line_height(px(size.link * 1.3))
                .font_weight(FontWeight::MEDIUM)
                .text_color(rgb(LINK))
                .hover(|style| style.underline())
                .cursor_pointer()
                .child(label)
                .on_click(cx.listener(move |this, _, _, cx| {
                    cx.stop_propagation();
                    this.open_end_card(index, cx);
                }))
                .into_any_element()
        });
        [details, button]
    }
}

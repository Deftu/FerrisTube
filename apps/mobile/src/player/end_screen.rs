use std::rc::Rc;

use ferristube_innertube::{EndElement, EndTarget, Player as Found};
use ferristube_player::Phase;
use ferristube_text as text;
use ferristube_ui::icons::Icon;
use ferristube_ui::motion::APPEAR;
use ferristube_ui::theme::{black, white};
use gpui::prelude::*;
use gpui::{
    Animation, AnimationExt, App, Bounds, Context, Div, FontWeight, ObjectFit, Pixels, Point, Role, SharedString, Size,
    Stateful, Window, div, img, linear_color_stop, linear_gradient, point, px, relative, size,
};

use super::controls::SHOW;
use super::over_video::Over;
use super::{Player, PlayerEvent};
use crate::destination::Destination;
use crate::letters::beside;
use crate::video::Video;
use crate::video_row::ASPECT;

// One bit of `shown` for each.
const MOST: usize = 32;
// Everything below is guessed. The words grow with their card, between these sizes.
const TEXT: (f32, f32) = (10.0, 14.0);
const TEXT_SHARE: f32 = 0.085;
const RADIUS: f32 = 6.0;
const BORDER: f32 = 0.4;
const HIDE: (f32, f32) = (56.0, 32.0);
// The lower right corner of the picture, which belongs to the button that skips a part.
const SKIP: (f32, f32) = (280.0, 72.0);

// What the channel put over the last seconds of its video.
#[derive(Default)]
pub struct EndScreen {
    cards: Vec<EndCard>,
    // The cards that are on the video now, one bit for each.
    pub shown: u32,
    // Until another video plays.
    is_hidden: bool,
}

struct EndCard {
    element: EndElement,
    // Its title and its picture. Only a video has an id.
    card: Rc<Video>,
    // How long the video is, or how many a playlist has.
    badge: Option<SharedString>,
}

impl EndScreen {
    pub fn new(found: &Found) -> Self {
        Self { cards: found.end_screen.iter().take(MOST).map(Into::into).collect(), ..Self::default() }
    }
}

impl From<&EndElement> for EndCard {
    fn from(element: &EndElement) -> Self {
        let (id, badge) = match &element.target {
            EndTarget::Video(id) => (id.clone(), element.length.clone()),
            EndTarget::Playlist { .. } => (String::new(), element.details.clone()),
            EndTarget::Channel { .. } | EndTarget::Link(_) => (String::new(), None),
        };
        let (title, thumbnail) = (element.title.clone().into(), element.image.clone().map(Into::into));
        Self {
            card: Rc::new(Video { title, thumbnail, ..Video::with_id(id) }),
            badge: badge.map(Into::into),
            element: element.clone(),
        }
    }
}

// They were placed on a player of this shape, whatever shape the video has.
pub fn frame(picture: Bounds<Pixels>) -> Bounds<Pixels> {
    let width = picture.size.width.min(picture.size.height * ASPECT);
    Bounds::centered_at(picture.center(), size(width, width / ASPECT))
}

impl EndCard {
    fn place(&self, frame: Bounds<Pixels>) -> Bounds<Pixels> {
        let Size { width, height } = frame.size;
        let (left, top, width, height) = self.element.bounds(width.into(), height.into());
        Bounds::new(frame.origin + point(px(left), px(top)), size(px(width), px(height)))
    }

    fn destination(&self) -> Destination {
        let video = |id: &str, playlist: Option<&String>| Destination::Video {
            id: id.to_owned(),
            start: 0.0,
            playlist: playlist.cloned(),
            comment: None,
        };
        match &self.element.target {
            EndTarget::Video(id) => video(id, None),
            EndTarget::Playlist { id, first_video: Some(first) } => video(first, Some(id)),
            EndTarget::Playlist { id, .. } => Destination::Playlist(id.clone()),
            EndTarget::Channel { id, .. } => Destination::channel(id.as_str()),
            EndTarget::Link(url) => Destination::at(url).unwrap_or_else(|| Destination::Outside(url.clone())),
        }
    }
}

impl Player {
    pub(super) fn has_end_screen(&self) -> bool {
        !self.end_screen.cards.is_empty()
    }

    // Once the video is over, the place belongs to what comes next.
    pub(super) fn due_end_cards(&self, cx: &Context<Self>) -> u32 {
        if !self.has_end_screen() || self.end_screen.is_hidden || !self.shows_over_video(cx) {
            return 0;
        }
        let status = self.status().filter(|status| status.phase != Phase::Ended && status.error.is_none());
        let Some(position) = status.map(|status| status.position) else { return 0 };
        let is_due = |card: &EndCard| (card.element.start..card.element.end).contains(&position);
        let due = self.end_screen.cards.iter().enumerate().filter(|(_, card)| is_due(card));
        due.fold(0, |bits, (index, _)| bits | 1 << index)
    }

    // Each with its place on a picture that lies there.
    fn end_cards_on(
        &self,
        picture: Bounds<Pixels>,
        cx: &Context<Self>,
    ) -> impl DoubleEndedIterator<Item = (usize, &EndCard, Bounds<Pixels>)> {
        let due = self.due_end_cards(cx);
        let frame = frame(picture);
        let taken = self.has_prompt().then(|| {
            let taken = size(px(SKIP.0), px(SKIP.1));
            Bounds::new(picture.bottom_right() - point(taken.width, taken.height), taken)
        });
        let cards = self.end_screen.cards.iter().enumerate().filter(move |(index, _)| due & 1 << index != 0);
        cards
            .map(move |(index, card)| (index, card, card.place(frame)))
            .filter(move |(_, _, place)| taken.is_none_or(|taken| !taken.intersects(place)))
    }

    fn hide_place(&self, picture: Bounds<Pixels>, window: &Window) -> Bounds<Pixels> {
        let corner = self.upper_corner(picture.size, window);
        let place = size(px(beside(12.0, HIDE.0)), px(beside(12.0, HIDE.1)));
        Bounds::new(picture.top_right() + point(-corner.x - place.width, corner.y), place)
    }

    pub(super) fn end_screen_at(&self, at: Point<Pixels>, window: &Window, cx: &Context<Self>) -> Option<Over> {
        let picture = self.place.whole(self.space(window));
        let mut cards = self.end_cards_on(picture, cx).rev().peekable();
        // Whoever taps before the cards are drawn never saw them.
        if self.end_screen.shown == 0 || cards.peek().is_none() {
            return None;
        }
        if self.hide_place(picture, window).contains(&at) {
            return Some(Over::HideEndScreen);
        }
        // The last one is on top.
        cards.find(|(_, _, place)| place.contains(&at)).map(|(index, ..)| Over::EndCard(index))
    }

    pub(super) fn hide_end_screen(&mut self, cx: &mut Context<Self>) {
        self.end_screen.is_hidden = true;
        cx.notify();
    }

    pub(super) fn open_end_card(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(card) = self.end_screen.cards.get(index) else { return };
        // The page can show its title at once.
        if matches!(card.element.target, EndTarget::Video(_)) {
            let video = card.card.clone();
            return self.open(video, 0.0, cx);
        }
        match card.destination().video() {
            Ok((video, start)) => self.open(video, start, cx),
            Err(to) => {
                if matches!(to, Destination::Outside(_)) {
                    self.set_playing(false, cx);
                }
                cx.emit(PlayerEvent::Go(to));
            }
        }
        cx.notify();
    }

    // `area` is how large the picture is.
    pub(super) fn render_end_screen(&self, area: Size<Pixels>, window: &Window, cx: &Context<Self>) -> Option<Div> {
        let picture = Bounds::new(Point::default(), area);
        let mut cards = self.end_cards_on(picture, cx).peekable();
        cards.peek()?;
        let appears = || Animation::new(SHOW).with_easing(|time| APPEAR.at(time));
        let cards = cards.map(|(index, card, place)| {
            let card = card.view(index, place, cx);
            // For screen readers. A finger goes to the area around it.
            let card = card.on_click(cx.listener(move |this, _, _, cx| this.open_end_card(index, cx)));
            card.with_animation(("end-card-comes", index), appears(), |card, time| card.opacity(time))
        });
        let place = self.hide_place(picture, window);
        let hide = div()
            .id("hide-end-screen")
            .role(Role::Button)
            .aria_label(text::player::HIDE_END_SCREEN.get())
            .absolute()
            .left(place.left())
            .top(place.top())
            .w(place.size.width)
            .h(place.size.height)
            .flex()
            .items_center()
            .justify_center()
            .rounded_full()
            .bg(black(0.6))
            .text_size(px(12.0))
            .font_weight(FontWeight::MEDIUM)
            .on_click(cx.listener(|this, _, _, cx| this.hide_end_screen(cx)))
            .child(text::player::HIDE_END_SCREEN.get());
        Some(div().absolute().inset_0().children(cards).child(hide))
    }
}

impl EndCard {
    fn view(&self, index: usize, place: Bounds<Pixels>, cx: &App) -> Stateful<Div> {
        let (title, picture) = self.card.look(cx);
        let Size { width, height } = place.size;
        let is_channel = matches!(self.element.target, EndTarget::Channel { .. });
        let radius = if is_channel { width / 2.0 } else { px(RADIUS) };
        let text = (width * TEXT_SHARE).clamp(px(TEXT.0), px(TEXT.1));
        // The channel's picture says enough.
        let words = (!is_channel).then(|| {
            let shade = linear_gradient(180.0, linear_color_stop(black(0.8), 0.0), linear_color_stop(black(0.0), 1.0));
            div().absolute().top_0().left_0().w_full().h(relative(0.5)).p(px(5.0)).rounded_t(radius).bg(shade).child(
                div().w_full().truncate().line_height(text * 1.3).font_weight(FontWeight::MEDIUM).child(title.clone()),
            )
        });
        let small = || {
            let small = div().absolute().right(px(4.0)).bottom(px(4.0)).px(px(4.0)).rounded(px(4.0)).bg(black(0.7));
            small.line_height(text * 1.4)
        };
        let badge = self.badge.clone().map(|badge| small().child(badge));
        let leads_out = matches!(self.element.target, EndTarget::Link(_));
        div()
            .id(("end-card", index))
            .role(Role::Button)
            .aria_label(title)
            .absolute()
            .left(place.left())
            .top(place.top())
            .w(width)
            .h(height)
            .rounded(radius)
            .bg(black(1.0))
            .text_size(text)
            .children(picture.map(|picture| {
                img(picture)
                    .size_full()
                    .aspect_ratio(self.element.aspect_ratio)
                    .rounded(radius)
                    .object_fit(ObjectFit::Cover)
            }))
            .children(words)
            .children(badge)
            .when(leads_out, |card| card.child(small().py(px(2.0)).child(Icon::External.view(12.0, white(1.0)))))
            .child(div().absolute().inset_0().rounded(radius).border_1().border_color(white(BORDER)))
    }
}

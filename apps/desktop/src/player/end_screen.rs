use std::time::Duration;

use ferristube_innertube::{EndElement, EndTarget, Player};
use ferristube_player::Phase;
use ferristube_tidy::Part;
use gpui::{App, Context, EventEmitter, ImageSource, SharedString};

use super::view::{PlayerView, Shape, Stage};
use crate::browser::open_in_browser;
use crate::extensions::{Extensions, hides};
use crate::motion::{APPEAR, Transition, VANISH};
use crate::navigation::{PageEvent, Place};
use crate::streamer::{YOU, is_hidden_channel, without_handles};

const FADE: Duration = Duration::from_millis(200);
const AT_ONCE: Duration = Duration::from_nanos(1);

// What the channel put over the last seconds of its video.
#[derive(Default)]
pub struct EndScreen {
    pub cards: Vec<EndCard>,
    pub hover: EndHover,
    pub is_hidden: bool,
    pub button: Fade,
}

pub struct EndCard {
    pub element: EndElement,
    pub title: SharedString,
    pub details: Option<SharedString>,
    pub length: Option<SharedString>,
    pub button: Option<SharedString>,
    pub image: Option<ImageSource>,
    pub shown: Fade,
    pub hovered: Fade,
}

pub struct Fade(Transition);

// Where the pointer is.
#[derive(Clone, Copy, Default)]
pub struct EndHover {
    pub index: usize,
    pub is_on_card: bool,
    pub is_on_panel: bool,
}

pub struct Subscribe {
    pub channel: SharedString,
    pub is_wanted: bool,
}

impl EventEmitter<PageEvent> for PlayerView {}
impl EventEmitter<Subscribe> for PlayerView {}

impl Default for Fade {
    fn default() -> Self {
        Self(Transition::at(0.0))
    }
}

impl Fade {
    pub fn value(&self) -> f32 {
        self.0.value()
    }

    fn go(&mut self, is_on: bool, reduces_motion: bool) -> bool {
        let (to, curve) = if is_on { (1.0, VANISH) } else { (0.0, APPEAR) };
        self.0.go(to, if reduces_motion { AT_ONCE } else { FADE }, curve);
        self.0.is_running()
    }
}

impl From<&EndElement> for EndCard {
    fn from(element: &EndElement) -> Self {
        let text = |text: &Option<String>| text.clone().map(SharedString::from);
        Self {
            title: element.title.clone().into(),
            details: text(&element.details),
            length: text(&element.length),
            button: text(&element.button),
            image: element.image.clone().map(Into::into),
            element: element.clone(),
            shown: Fade::default(),
            hovered: Fade::default(),
        }
    }
}

impl EndCard {
    // The person's own channel, which nobody may recognise.
    pub fn is_hidden(&self, cx: &App) -> bool {
        matches!(&self.element.target, EndTarget::Channel { id, .. } if is_hidden_channel(Some(&id.into()), cx))
    }

    pub fn label(&self, cx: &App) -> SharedString {
        if self.is_hidden(cx) { YOU.into() } else { without_handles(&self.title, cx) }
    }

    // The title and picture to show, which an extension can replace.
    pub fn look(&self, cx: &App) -> (SharedString, Option<ImageSource>) {
        let own = || (self.label(cx), self.image.clone().filter(|_| !self.is_hidden(cx)));
        let EndTarget::Video(id) = &self.element.target else { return own() };
        let Some(branded) = cx.global::<Extensions>().branding(id, &self.title, cx) else { return own() };
        let title = without_handles(branded.title.as_ref().unwrap_or(&self.title), cx);
        (title, branded.picture(false, cx.global::<Extensions>().tidy()).or_else(|| self.image.clone()))
    }
}

impl EndHover {
    fn is_at(self, index: usize) -> bool {
        self.index == index && (self.is_on_card || self.is_on_panel)
    }
}

impl EndScreen {
    pub fn new(player: &Player) -> Self {
        let cards = player.end_screen.iter().take(u32::BITS as usize).map(Into::into).collect();
        Self { cards, ..Self::default() }
    }
}

impl PlayerView {
    // One bit for each card whose time it is, also while they are hidden.
    pub(super) fn due_end_cards(&self, cx: &App) -> u32 {
        let is_possible = self.shape == Shape::Page && matches!(self.stage, Stage::Video);
        if self.end_screen.cards.is_empty() || !is_possible || hides(Part::EndCards, cx) {
            return 0;
        }
        let Some(status) = self.status().filter(|status| status.phase != Phase::Ended && status.error.is_none()) else {
            return 0;
        };
        let is_due = |card: &EndCard| (card.element.start..card.element.end).contains(&status.position);
        let due = self.end_screen.cards.iter().enumerate().filter(|(_, card)| is_due(card));
        due.fold(0, |bits, (index, _)| bits | 1 << index)
    }

    // Returns whether anything still fades.
    pub(super) fn animate_end_screen(&mut self, cx: &App) -> bool {
        if self.end_screen.cards.is_empty() {
            return false;
        }
        let (due, reduces_motion) = (self.due_end_cards(cx), cx.reduce_motion());
        let EndScreen { cards, hover, is_hidden, button } = &mut self.end_screen;
        let mut is_running = button.go(due != 0, reduces_motion);
        for (index, card) in cards.iter_mut().enumerate() {
            let is_shown = !*is_hidden && due & 1 << index != 0;
            is_running |= card.shown.go(is_shown, reduces_motion);
            is_running |= card.hovered.go(is_shown && hover.is_at(index), reduces_motion);
        }
        is_running
    }

    pub fn show_subscription(&mut self, channel: &str, is_subscribed: bool, cx: &mut Context<Self>) {
        for card in &mut self.end_screen.cards {
            if let EndTarget::Channel { id, is_subscribed: shown, .. } = &mut card.element.target
                && id == channel
            {
                *shown = is_subscribed;
            }
        }
        if let Some((id, shown)) = &mut self.facts.subscription
            && id == channel
        {
            *shown = is_subscribed;
        }
        self.show_watermark_subscription(channel, is_subscribed);
        cx.notify();
    }

    pub(super) fn hover_end_card(
        &mut self,
        index: usize,
        is_hovered: bool,
        cx: &mut Context<Self>,
        part: fn(&mut EndHover) -> &mut bool,
    ) {
        let hover = &mut self.end_screen.hover;
        if hover.index != index {
            // The next card can hear of the pointer before the last one does.
            if !is_hovered {
                return;
            }
            *hover = EndHover { index, ..EndHover::default() };
        }
        *part(hover) = is_hovered;
        cx.notify();
    }

    pub(super) fn open_end_card(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(card) = self.end_screen.cards.get(index) else { return };
        let place = match &card.element.target {
            EndTarget::Video(id) => Place::video(id),
            EndTarget::Playlist { id, first_video: Some(video_id) } => {
                Place::Video { video_id: video_id.clone(), start: 0.0, playlist: Some(id.clone()), comment: None }
            }
            EndTarget::Playlist { id, .. } => Place::Playlist(id.clone()),
            EndTarget::Channel { id, .. } => Place::channel(id),
            EndTarget::Link(url) => {
                let Some(place) = Place::at(url) else {
                    open_in_browser(url, cx);
                    self.set_playing(false, cx);
                    return;
                };
                place
            }
        };
        cx.emit(PageEvent::Go(place));
    }
}

use std::mem::take;
use std::ops::Deref;
use std::ptr;
use std::sync::Arc;

use ferristube_tidy::{Hiding, Listed, Part, Types};
use gpui::{App, ListState};

use crate::cards::CardView;
use crate::extensions::Extensions;

// Shows only the cards that aren't hidden. The others stay for when the user wants them back.
#[derive(Default)]
pub struct CardList {
    shown: Vec<CardView>,
    // Each with its place among all cards, in order.
    hidden: Vec<(usize, CardView)>,
}

// Where a list is, which decides what it can hide.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Spot {
    Home,
    Subscriptions,
    Search,
    Related,
    Channel,
    Elsewhere,
}

// What a view hides. Renewed when the settings change.
pub struct Sieve {
    spot: Spot,
    hiding: Option<Arc<Hiding>>,
    types: Types,
    hides_shorts: bool,
    hides_shelves: bool,
    hides_chips: bool,
    hides_posts: bool,
    hides_trailer: bool,
}

impl Spot {
    fn shorts(self) -> Part {
        match self {
            Self::Home => Part::ShortsOnHome,
            Self::Subscriptions => Part::ShortsInSubscriptions,
            Self::Search | Self::Related => Part::ShortsInSearch,
            Self::Channel => Part::ShortsOnChannels,
            Self::Elsewhere => Part::ShortsElsewhere,
        }
    }

    fn shelves(self) -> Option<Part> {
        match self {
            Self::Home | Self::Subscriptions => Some(Part::FeedShelves),
            Self::Search => Some(Part::SearchShelves),
            _ => None,
        }
    }

    fn has_types(self, types: Types) -> bool {
        match self {
            Self::Home | Self::Subscriptions | Self::Related => true,
            // Whoever searches for a song wants to find it.
            Self::Search => types.are_hidden_in_search,
            _ => false,
        }
    }

    // The other places are for what someone chose to see.
    fn has_hiding(self) -> bool {
        matches!(self, Self::Home | Self::Search | Self::Related)
    }
}

impl Sieve {
    pub fn new(spot: Spot) -> Self {
        Self {
            spot,
            hiding: None,
            types: Types::default(),
            hides_shorts: false,
            hides_shelves: false,
            hides_chips: false,
            hides_posts: false,
            hides_trailer: false,
        }
    }

    // Returns whether the lists need another `CardList::sift`.
    pub fn renew(&mut self, cx: &App) -> bool {
        let tidy = cx.global::<Extensions>().tidy();
        let hiding = tidy.hiding.as_ref().filter(|_| self.spot.has_hiding());
        let hides_shorts = tidy.hides(self.spot.shorts());
        let hides_shelves = self.spot.shelves().is_some_and(|part| tidy.hides(part));
        let hides_chips = matches!(self.spot, Spot::Home | Spot::Subscriptions) && tidy.hides(Part::FeedChips);
        let has_posts = matches!(self.spot, Spot::Home | Spot::Subscriptions | Spot::Search);
        let hides_posts = has_posts && tidy.hides(Part::Posts);
        let hides_trailer = self.spot == Spot::Channel && tidy.hides(Part::ChannelTrailer);
        let is_same_hiding = match (&self.hiding, hiding) {
            (None, None) => true,
            (Some(old), Some(new)) => ptr::eq(&**old, &**new),
            _ => false,
        };
        let types = if self.spot.has_types(tidy.types) { tidy.types } else { Types::default() };
        let hides = (hides_shorts, hides_shelves, hides_chips, hides_posts, hides_trailer);
        let had = (self.hides_shorts, self.hides_shelves, self.hides_chips, self.hides_posts, self.hides_trailer);
        if is_same_hiding && types == self.types && hides == had {
            return false;
        }
        self.hiding = hiding.cloned();
        self.types = types;
        (self.hides_shorts, self.hides_shelves, self.hides_chips, self.hides_posts, self.hides_trailer) = hides;
        true
    }

    pub fn hides_listed(&self, listed: &Listed) -> bool {
        self.hiding.as_ref().is_some_and(|hiding| hiding.hides(listed)) || self.types.hides(listed)
    }

    pub fn hides_shorts(&self) -> bool {
        self.hides_shorts
    }

    pub fn hides_chips(&self) -> bool {
        self.hides_chips
    }

    pub fn hides(&self, card: &CardView, is_on_shelf: bool) -> bool {
        (self.hides_shelves && is_on_shelf)
            || (self.hides_shorts && card.leads_to_short())
            || (self.hides_posts && matches!(card, CardView::Post(_)))
            || (self.hides_trailer && card.is_trailer())
            || card.listed().is_some_and(|listed| self.hides_listed(&listed))
    }

    fn is_open(&self) -> bool {
        let hides = [self.hides_shorts, self.hides_shelves, self.hides_posts, self.hides_trailer];
        self.hiding.is_none() && self.types.is_empty() && !hides.contains(&true)
    }
}

impl CardList {
    // Without a sieve, everything shows.
    pub fn extend(&mut self, cards: impl IntoIterator<Item = CardView>, sieve: Option<&Sieve>, is_shelf: bool) {
        let Some(sieve) = sieve.filter(|sieve| !sieve.is_open()) else {
            self.shown.extend(cards);
            return;
        };
        for card in cards {
            if sieve.hides(&card, is_shelf) {
                self.hidden.push((self.count(), card));
            } else {
                self.shown.push(card);
            }
        }
    }

    pub fn sift(&mut self, sieve: Option<&Sieve>, is_shelf: bool) {
        let Self { mut shown, hidden } = take(self);
        for (place, card) in hidden {
            shown.insert(place.min(shown.len()), card);
        }
        self.extend(shown, sieve, is_shelf);
    }

    pub fn hidden(&self) -> impl Iterator<Item = &CardView> {
        self.hidden.iter().map(|(_, card)| card)
    }

    // With the hidden ones.
    pub fn count(&self) -> usize {
        self.shown.len() + self.hidden.len()
    }

    // Where a shown card is among all of them.
    pub fn place(&self, shown: usize) -> usize {
        self.hidden.iter().fold(shown, |place, (hidden, _)| if *hidden <= place { place + 1 } else { place })
    }
}

impl Deref for CardList {
    type Target = [CardView];

    fn deref(&self) -> &[CardView] {
        &self.shown
    }
}

// Scrolls to the row that Tab has just reached, and to the one after it. Tab only finds what is drawn.
pub fn reveal_row(list: &ListState, row: usize, last: &mut Option<usize>) {
    let neighbour = match last.replace(row) {
        Some(last) if last == row => None,
        Some(last) if last > row => row.checked_sub(1),
        _ => (row + 1 < list.item_count()).then_some(row + 1),
    };
    for row in neighbour.into_iter().chain([row]) {
        list.scroll_to_reveal_item(row);
    }
}

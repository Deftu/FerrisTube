use std::ptr;
use std::sync::Arc;

use crate::hiding::{Hiding, Listed};
use crate::options::Tidy;
use crate::part::Part;
use crate::types::Types;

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

    // Returns whether the lists have to be gone through again.
    pub fn renew(&mut self, tidy: &Tidy) -> bool {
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

    pub fn hides_posts(&self) -> bool {
        self.hides_posts
    }

    pub fn hides_trailer(&self) -> bool {
        self.hides_trailer
    }

    pub fn hides_shelves(&self) -> bool {
        self.hides_shelves
    }

    // Whether it hides nothing at all.
    pub fn is_open(&self) -> bool {
        let hides = [self.hides_shorts, self.hides_shelves, self.hides_posts, self.hides_trailer];
        self.hiding.is_none() && self.types.is_empty() && !hides.contains(&true)
    }
}

use std::ops::Deref;

use ferristube_tidy::Sifted;
pub use ferristube_tidy::{Sieve, Spot};
use gpui::ListState;

use crate::cards::CardView;

#[derive(Default)]
pub struct CardList(Sifted<CardView>);

pub fn is_sifted_out(sieve: &Sieve, card: &CardView, is_on_shelf: bool) -> bool {
    (sieve.hides_shelves() && is_on_shelf)
        || (sieve.hides_shorts() && card.leads_to_short())
        || (sieve.hides_posts() && matches!(card, CardView::Post(_)))
        || (sieve.hides_trailer() && card.is_trailer())
        || card.listed().is_some_and(|listed| sieve.hides_listed(&listed))
}

impl CardList {
    // Without a sieve, everything shows.
    pub fn extend(&mut self, cards: impl IntoIterator<Item = CardView>, sieve: Option<&Sieve>, is_shelf: bool) {
        self.0.extend(cards, hider(sieve, is_shelf));
    }

    pub fn sift(&mut self, sieve: Option<&Sieve>, is_shelf: bool) {
        self.0.sift(hider(sieve, is_shelf));
    }
}

fn hider(sieve: Option<&Sieve>, is_shelf: bool) -> Option<impl Fn(&CardView) -> bool> {
    sieve.filter(|sieve| !sieve.is_open()).map(|sieve| move |card: &CardView| is_sifted_out(sieve, card, is_shelf))
}

impl Deref for CardList {
    type Target = Sifted<CardView>;

    fn deref(&self) -> &Sifted<CardView> {
        &self.0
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

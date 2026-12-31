use std::cell::Cell;
use std::ops::Range;
use std::rc::Rc;

use gpui::{ListPlace, ListState};

// Keeps what is at the upper edge of a list there while its lines are made anew for another width. A line can have several
// items then, or only one again.
#[derive(Clone, Default)]
pub struct Stand(Rc<Cell<Option<Place>>>);

#[derive(Clone, Copy)]
struct Place {
    at: At,
    place: ListPlace,
}

#[derive(Clone, Copy)]
enum At {
    // One of the lines before those with items.
    Above(usize),
    Item(usize),
    End,
}

impl Stand {
    // Once the list was scrolled, by whomever, or has other items.
    pub fn forget(&self) {
        self.0.set(None);
    }

    // To call before the lines change. `above` is how many lines the list has before `lines`.
    pub fn note(&self, list: &ListState, lines: &[Range<usize>], above: usize) {
        // On the way back, the place from before counts: the item needn't be the first one of its line now, and on a wider
        // screen the end of the list can have moved it.
        if self.0.get().is_some() {
            return;
        }
        let place = list.place();
        let at = match place.item_ix.checked_sub(above) {
            None => At::Above(place.item_ix),
            Some(line) => lines.get(line).map_or(At::End, |line| At::Item(line.start)),
        };
        self.0.set(Some(Place { at, place }));
    }

    // To call once the lines are there.
    pub fn find(&self, list: &ListState, lines: &[Range<usize>], above: usize) {
        let Some(Place { at, place }) = self.0.get() else { return };
        let item_ix = match at {
            At::Above(line) => line,
            At::Item(item) => above + lines.partition_point(|line| line.end <= item),
            At::End => above + lines.len(),
        };
        list.go_to_place(ListPlace { item_ix, ..place });
    }
}

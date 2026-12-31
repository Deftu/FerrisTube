use std::collections::HashSet;
use std::hash::{BuildHasher, Hash, Hasher, RandomState};
use std::sync::Arc;

use ferristube_tidy::Needle;
use gpui::TextSpot;

use super::texts::Told;

// All places where the word is.
#[derive(Clone, Default)]
pub struct Found {
    // Only the texts that have it.
    hits: Vec<Hit>,
    // What the letters of a drawn text are compared with, so that only those are marked that count.
    keys: HashSet<u64>,
    spots: HashSet<TextSpot>,
    hasher: RandomState,
}

#[derive(Clone, Copy)]
struct Hit {
    // Its place in the list of texts.
    text: usize,
    // How many places come before those in this text.
    before: usize,
    count: usize,
}

// One place: which text, and which of the places in it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Place {
    pub text: usize,
    pub nth: usize,
}

impl Found {
    // `known` is what was found for the same word in the first `same` texts.
    pub fn new(needle: &Needle, texts: &Arc<Vec<Told>>, known: Option<(Self, usize)>) -> Self {
        let (mut found, same) = known.unwrap_or_default();
        found.hits.truncate(found.hits.partition_point(|hit| hit.text < same));
        for (text, told) in texts.iter().enumerate().skip(same) {
            let count = needle.find_in(&told.text).count();
            if count > 0 {
                let before = found.count();
                found.hits.push(Hit { text, before, count });
                found.keys.insert(found.key(told.spot, &told.text));
                found.spots.insert(told.spot);
            }
        }
        found
    }

    pub fn count(&self) -> usize {
        self.hits.last().map_or(0, |hit| hit.before + hit.count)
    }

    pub fn place(&self, index: usize) -> Option<Place> {
        let after = self.hits.partition_point(|hit| hit.before <= index);
        let hit = self.hits.get(after.checked_sub(1)?)?;
        let nth = index - hit.before;
        (nth < hit.count).then_some(Place { text: hit.text, nth })
    }

    // Of the first place that is at `place` or after it. Goes on at the top.
    pub fn index_from(&self, place: Place) -> Option<usize> {
        let at = self.hits.partition_point(|hit| hit.text < place.text);
        let here = self.hits.get(at).filter(|hit| hit.text == place.text);
        if let Some(hit) = here.filter(|hit| place.nth < hit.count) {
            return Some(hit.before + place.nth);
        }
        let next = self.hits.get(at + usize::from(here.is_some())).or(self.hits.first())?;
        Some(next.before)
    }

    pub fn has_text(&self, spot: TextSpot, text: &str) -> bool {
        self.keys.contains(&self.key(spot, text))
    }

    pub fn has_spot(&self, spot: TextSpot) -> bool {
        self.spots.contains(&spot)
    }

    fn key(&self, spot: TextSpot, text: &str) -> u64 {
        let mut hasher = self.hasher.build_hasher();
        spot.hash(&mut hasher);
        text.hash(&mut hasher);
        hasher.finish()
    }
}

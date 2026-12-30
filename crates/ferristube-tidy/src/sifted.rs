use std::mem::take;
use std::ops::Deref;

// Shows only what isn't hidden. The others stay for when the user wants them back.
#[derive(Debug)]
pub struct Sifted<T> {
    shown: Vec<T>,
    // Each with its place among all of them, in order.
    hidden: Vec<(usize, T)>,
}

impl<T> Default for Sifted<T> {
    fn default() -> Self {
        Self { shown: Vec::new(), hidden: Vec::new() }
    }
}

impl<T> Sifted<T> {
    // Without `hides`, everything shows.
    pub fn extend(&mut self, items: impl IntoIterator<Item = T>, hides: Option<impl Fn(&T) -> bool>) {
        let Some(hides) = hides else {
            self.shown.extend(items);
            return;
        };
        for item in items {
            if hides(&item) {
                self.hidden.push((self.count(), item));
            } else {
                self.shown.push(item);
            }
        }
    }

    pub fn sift(&mut self, hides: Option<impl Fn(&T) -> bool>) {
        let Self { mut shown, hidden } = take(self);
        for (place, item) in hidden {
            shown.insert(place.min(shown.len()), item);
        }
        self.extend(shown, hides);
    }

    pub fn hidden(&self) -> impl Iterator<Item = &T> {
        self.hidden.iter().map(|(_, item)| item)
    }

    // Every one of them, in no order.
    pub fn all_mut(&mut self) -> impl Iterator<Item = &mut T> {
        self.shown.iter_mut().chain(self.hidden.iter_mut().map(|(_, item)| item))
    }

    // With the hidden ones.
    pub fn count(&self) -> usize {
        self.shown.len() + self.hidden.len()
    }

    // Where a shown one is among all of them.
    pub fn place(&self, shown: usize) -> usize {
        self.hidden.iter().fold(shown, |place, (hidden, _)| if *hidden <= place { place + 1 } else { place })
    }

    pub fn clear(&mut self) {
        self.shown.clear();
        self.hidden.clear();
    }
}

impl<T> Deref for Sifted<T> {
    type Target = [T];

    fn deref(&self) -> &[T] {
        &self.shown
    }
}

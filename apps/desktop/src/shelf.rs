use std::cell::Cell;
use std::ops::{Deref, DerefMut};

use gpui::{App, Context, Entity};

// Of all kinds together. What is left of an older page is where it was scrolled, and it loads again.
const MOST: usize = 24;

thread_local! {
    // Goes up with every page that is opened or left, so that pages of different kinds can be compared.
    static USES: Cell<u64> = const { Cell::new(0) };
}

// Pages that wait for somebody who comes back, in the order of their last use.
pub struct Shelf<T> {
    pages: Vec<T>,
    uses: Vec<u64>,
}

// What is on one shelf.
#[derive(Clone, Copy, Default)]
pub struct Filling {
    count: usize,
    // When the oldest page that may go was last used.
    oldest: Option<u64>,
}

pub trait HasShelf: Sized {
    fn filling(&self, cx: &App) -> Filling;

    fn drop_page(&mut self, used: u64, cx: &mut Context<Self>);
}

impl<T> Default for Shelf<T> {
    fn default() -> Self {
        Self { pages: Vec::new(), uses: Vec::new() }
    }
}

impl<T> Deref for Shelf<T> {
    type Target = [T];

    fn deref(&self) -> &[T] {
        &self.pages
    }
}

impl<T> DerefMut for Shelf<T> {
    fn deref_mut(&mut self) -> &mut [T] {
        &mut self.pages
    }
}

impl<T> Shelf<T> {
    pub fn push(&mut self, page: T) {
        self.pages.push(page);
        self.uses.push(USES.replace(USES.get() + 1));
    }

    pub fn remove(&mut self, index: usize) -> T {
        self.uses.remove(index);
        self.pages.remove(index)
    }

    // The first one that fits.
    pub fn take(&mut self, is_it: impl FnMut(&T) -> bool) -> Option<T> {
        let index = self.pages.iter().position(is_it)?;
        Some(self.remove(index))
    }

    pub fn clear(&mut self) {
        self.pages.clear();
        self.uses.clear();
    }

    pub fn filling(&self, may_go: impl Fn(&T) -> bool) -> Filling {
        let mut pages = self.pages.iter().zip(&self.uses);
        Filling { count: self.pages.len(), oldest: pages.find(|(page, _)| may_go(page)).map(|(_, used)| *used) }
    }

    pub fn drop_page(&mut self, used: u64) {
        if let Some(index) = self.uses.iter().position(|one| *one == used) {
            self.remove(index);
        }
    }
}

pub trait AnyShelf {
    fn filling(&self, cx: &App) -> Filling;

    fn drop_page(&self, used: u64, cx: &mut App);
}

impl<T: HasShelf + 'static> AnyShelf for Entity<T> {
    fn filling(&self, cx: &App) -> Filling {
        self.read(cx).filling(cx)
    }

    fn drop_page(&self, used: u64, cx: &mut App) {
        self.update(cx, |this, cx| this.drop_page(used, cx));
    }
}

// Goes after a page has opened, which is the newest then.
pub fn make_room(shelves: &[&dyn AnyShelf], cx: &mut App) {
    loop {
        let (mut count, mut oldest) = (0, None::<(u64, &dyn AnyShelf)>);
        for shelf in shelves {
            let filling = shelf.filling(cx);
            count += filling.count;
            if let Some(used) = filling.oldest.filter(|used| oldest.is_none_or(|(other, _)| *used < other)) {
                oldest = Some((used, *shelf));
            }
        }
        match oldest {
            Some((used, shelf)) if count > MOST => shelf.drop_page(used, cx),
            _ => break,
        }
    }
}

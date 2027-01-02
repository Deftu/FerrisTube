mod buttons;
mod title;

use gpui::prelude::*;
use gpui::{App, Context, Entity, EventEmitter, Task};

pub use self::buttons::room;
pub use self::title::PageTitle;
use crate::navigation::Place;
use crate::page_menu::PageMenu;
use crate::scroll_place::ScrollPlace;

// In each direction. One takes a few hundred bytes, as the pages themselves keep what they have loaded.
const MOST: usize = 100;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Toward {
    Back,
    Ahead,
}

pub struct Visit {
    pub place: Place,
    // Nothing for the top.
    pub scroll: Option<ScrollPlace>,
    pub title: PageTitle,
}

pub enum WayEvent {
    // This many pages at once.
    Walk(Toward, usize),
    Reload,
}

// The pages that Back and Forward lead to, and the buttons for them.
pub struct Way {
    // The nearest last.
    back: Vec<Visit>,
    ahead: Vec<Visit>,
    menu: Entity<PageMenu>,
    // While a button is held down, until its menu opens.
    hold: Option<Task<()>>,
    // The menu is open, and letting go of the button isn't a click any more.
    was_held: bool,
}

impl EventEmitter<WayEvent> for Way {}

impl Way {
    pub fn new(cx: &mut Context<Self>) -> Self {
        Self { back: Vec::new(), ahead: Vec::new(), menu: cx.new(PageMenu::new), hold: None, was_held: false }
    }

    // For another page that the person opens from this one.
    pub fn leave(&mut self, visit: Visit, cx: &mut Context<Self>) {
        self.ahead.clear();
        push(&mut self.back, visit);
        cx.notify();
    }

    // Where that leads. `now` is the page that is left. Nothing if the way isn't that long.
    pub fn walk(&mut self, toward: Toward, steps: usize, now: Visit, cx: &mut Context<Self>) -> Option<Visit> {
        let (from, to) = match toward {
            Toward::Back => (&mut self.back, &mut self.ahead),
            Toward::Ahead => (&mut self.ahead, &mut self.back),
        };
        let at = from.len().checked_sub(steps)?;
        let mut passed = from.drain(at..);
        let target = passed.next()?;
        push(to, now);
        passed.rev().for_each(|visit| push(to, visit));
        cx.notify();
        Some(target)
    }

    // The last page without a player. Another video would only start playing.
    pub fn leave_videos(&mut self, cx: &mut Context<Self>) -> Option<Visit> {
        while self.back.last().is_some_and(|visit| visit.place.has_player()) {
            self.back.pop();
        }
        self.ahead.clear();
        cx.notify();
        self.back.pop()
    }

    // For when someone else is signed in, who mustn't read these.
    pub fn forget_titles(&mut self, cx: &mut Context<Self>) {
        self.back.iter_mut().chain(&mut self.ahead).for_each(|visit| visit.title.forget());
        cx.notify();
    }

    pub fn has(&self, toward: Toward) -> bool {
        !self.list(toward).is_empty()
    }

    pub fn is_menu_open(&self, cx: &App) -> bool {
        self.menu.read(cx).is_shown()
    }

    fn list(&self, toward: Toward) -> &[Visit] {
        match toward {
            Toward::Back => &self.back,
            Toward::Ahead => &self.ahead,
        }
    }
}

fn push(list: &mut Vec<Visit>, visit: Visit) {
    if list.len() == MOST {
        list.remove(0);
    }
    list.push(visit);
}

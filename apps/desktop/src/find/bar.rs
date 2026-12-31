use std::mem::{replace, take};
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use ferristube_tidy::Needle;
use gpui::prelude::*;
use gpui::{Bounds, Context, Entity, FocusHandle, Focusable, Pixels, SharedString, Subscription, Task, Window};

use super::marks::{Current, Marks};
use super::reveal::Reveal;
use super::search::{Found, Place};
use super::texts::Told;
use super::{More, Target, Texts};
use crate::motion::{Presence, Transition};
use crate::text_input::{Edited, TextInput};
use crate::theme::Theme;

// How long the page can change before the bar looks at it again.
const PAUSE: Duration = Duration::from_millis(120);
// Looking takes at most this share of the time.
const SHARE: u32 = 20;
// More letters than these are searched beside the interface.
const AT_ONCE: usize = 300_000;

// Finds words on the page that is open.
pub struct FindBar {
    pub(super) input: Entity<TextInput>,
    pub(super) focus: FocusHandle,
    // Of the buttons.
    pub(super) stops: [FocusHandle; 3],
    pub(super) presence: Presence,
    pub(super) target: Option<Target>,
    pub(super) room: Room,
    pub(super) is_rtl: bool,
    // What had the focus before.
    back: Option<FocusHandle>,
    // Is filled again and again.
    texts: Texts,
    told: Arc<Vec<Told>>,
    // How many of them `found` knows.
    searched: usize,
    has_looked: bool,
    needle: Option<Arc<Needle>>,
    found: Rc<Found>,
    pub(super) current: Option<Current>,
    index: Option<usize>,
    // Its text's place in `told`, for when the text is gone.
    near: usize,
    // Whether the person has been brought there.
    is_seen: bool,
    // The word is new, so the page goes to the first place.
    is_typed: bool,
    // A step that was asked for before anything was found.
    wanted: Option<bool>,
    more: More,
    // The next page was asked for, and the first place in it is wanted.
    goes_on: bool,
    // That page had nothing, so the next step starts over.
    is_through: bool,
    pub(super) label: SharedString,
    pause: Duration,
    look: Option<Task<()>>,
    search: Option<Task<()>>,
    pub(super) reveal: Option<Reveal>,
    // How far it has made way for what it would cover.
    pub(super) aside: Transition,
    _edits: Subscription,
}

// Where the bar can be.
#[derive(Clone, Copy, Default)]
pub struct Room {
    pub page: Bounds<Pixels>,
    // The bar stays off it.
    pub player: Option<Bounds<Pixels>>,
    // Lies over the page, so nothing below it counts as in view.
    pub miniplayer: Option<Bounds<Pixels>>,
}

impl FindBar {
    pub fn new(cx: &mut Context<Self>) -> Self {
        let input = cx.new(|cx| TextInput::new("Find on this page", cx));
        Self {
            _edits: cx.subscribe(&input, |this, _, _: &Edited, cx| {
                this.is_typed = true;
                cx.notify();
            }),
            input,
            focus: cx.focus_handle(),
            stops: [(); 3].map(|()| cx.focus_handle()),
            presence: Presence::hidden(),
            target: None,
            room: Room::default(),
            is_rtl: false,
            back: None,
            texts: Texts::default(),
            told: Arc::default(),
            searched: 0,
            has_looked: false,
            needle: None,
            found: Rc::default(),
            current: None,
            index: None,
            near: 0,
            is_seen: false,
            is_typed: false,
            wanted: None,
            more: More::Nothing,
            goes_on: false,
            is_through: false,
            label: SharedString::default(),
            pause: Duration::ZERO,
            look: None,
            search: None,
            reveal: None,
            aside: Transition::at(0.0),
        }
    }

    pub fn is_open(&self) -> bool {
        self.presence.is_shown()
    }

    pub fn open(&mut self, target: Target, window: &mut Window, cx: &mut Context<Self>) {
        if !self.is_open() {
            self.forget();
            self.presence.set(true);
            self.target = Some(target);
            self.needle = Needle::new(self.input.read(cx).text()).map(Arc::new);
            // Only now do the texts on the page say where they are.
            self.mark(window, cx);
        }
        if !self.focus.contains_focused(window, cx) {
            self.back = window.focused(cx);
        }
        self.input.update(cx, TextInput::select_everything);
        window.focus(&self.input.focus_handle(cx), cx);
        cx.notify();
    }

    pub fn close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.is_open() {
            return;
        }
        self.presence.set(false);
        self.forget();
        window.set_text_marks(None);
        let back = self.back.take();
        if let Some(back) = back.filter(|_| self.focus.contains_focused(window, cx)) {
            window.focus(&back, cx);
        }
        cx.notify();
    }

    fn forget(&mut self) {
        self.target = None;
        self.told = Arc::default();
        self.searched = 0;
        self.has_looked = false;
        self.found = Rc::default();
        self.current = None;
        self.index = None;
        self.near = 0;
        self.is_seen = false;
        self.is_typed = false;
        self.wanted = None;
        self.more = More::Nothing;
        self.goes_on = false;
        self.is_through = false;
        self.pause = Duration::ZERO;
        self.look = None;
        self.search = None;
        self.reveal = None;
        self.aside = Transition::at(0.0);
    }

    // Belongs in every frame of the window. Whatever changed on the page has led to one.
    pub fn follow(&mut self, now: Option<(Target, Room)>, window: &Window, cx: &mut Context<Self>) {
        if !self.is_open() {
            return;
        }
        let Some((target, room)) = now else {
            return cx.defer_in(window, |this, window, cx| this.close(window, cx));
        };
        self.room = room;
        if self.target.as_ref() != Some(&target) {
            self.forget();
            self.target = Some(target);
        }
        if take(&mut self.is_typed) {
            cx.defer_in(window, |this, window, cx| this.take_word(window, cx));
        }
        if self.look.is_none() {
            let pause = self.pause;
            self.look = Some(cx.spawn_in(window, async move |this, cx| {
                if !pause.is_zero() {
                    cx.background_executor().timer(pause).await;
                }
                let _ = this.update_in(cx, |this, window, cx| this.look(window, cx));
            }));
        }
    }

    fn look(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.look = None;
        let Some(target) = self.target.clone().filter(|_| self.is_open()) else { return };
        let start = Instant::now();
        let mut texts = take(&mut self.texts);
        texts.begin();
        window.each_markable_text(|spot, text| texts.note_drawn(spot, text));
        target.texts(&mut texts, cx);
        let same = self.told.iter().zip(&texts.told).take_while(|(old, new)| old.is_same(new)).count();
        let is_new = same < self.told.len() || same < texts.told.len();
        if is_new {
            let old = replace(&mut self.told, Arc::new(take(&mut texts.told)));
            // Its room is used again.
            texts.told = Arc::try_unwrap(old).unwrap_or_default();
        }
        self.texts = texts;
        self.searched = self.searched.min(same);
        self.pause = PAUSE.max(start.elapsed() * SHARE);
        let more = target.more(cx);
        let has_more_changed = replace(&mut self.more, more) != more;
        if is_new || !replace(&mut self.has_looked, true) {
            self.search(false, window, cx);
        } else if has_more_changed && self.search.is_none() {
            self.go_on(window, cx);
            self.describe(cx);
        }
    }

    fn take_word(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let needle = Needle::new(self.input.read(cx).text()).map(Arc::new);
        if self.needle == needle || !self.is_open() {
            return;
        }
        self.needle = needle;
        self.searched = 0;
        // Of the last word, where nobody has been.
        if !self.is_seen {
            self.current = None;
        }
        self.goes_on = false;
        self.is_through = false;
        // Before that, the first look at the page does it.
        if self.has_looked {
            self.search(true, window, cx);
        } else {
            self.wanted = Some(true);
        }
    }

    fn search(&mut self, is_new_word: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(needle) = self.needle.clone() else {
            return self.receive(Found::default(), is_new_word, window, cx);
        };
        let known = (self.searched > 0).then(|| ((*self.found).clone(), self.searched));
        let told = self.told.clone();
        let letters: usize = told.iter().skip(self.searched).map(|told| told.text.len()).sum();
        if letters <= AT_ONCE {
            self.search = None;
            return self.receive(Found::new(&needle, &told, known), is_new_word, window, cx);
        }
        // The page can change again before this has come to an end.
        let is_new_word = is_new_word || self.search.is_some() && !self.is_seen;
        self.search = Some(cx.spawn_in(window, async move |this, cx| {
            let found = cx.background_executor().spawn(async move { Found::new(&needle, &told, known) }).await;
            let _ = this.update_in(cx, |this, window, cx| this.receive(found, is_new_word, window, cx));
        }));
    }

    fn receive(&mut self, found: Found, is_new_word: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.search = None;
        self.searched = self.told.len();
        self.found = Rc::new(found);
        let start = self.start(window);
        let index = start.and_then(|(text, start)| self.index_at(text, start));
        self.set_current(index);
        self.mark(window, cx);
        if is_new_word && self.current.is_some() {
            self.bring(window, cx);
        }
        self.go_on(window, cx);
        match self.wanted.take() {
            Some(is_forward) if self.is_seen => self.step(is_forward, window, cx),
            // The first step leads to where the page is now.
            Some(_) if self.current.is_some() => self.bring(window, cx),
            _ => {}
        }
        self.describe(cx);
    }

    // Where the person is: a text, and how far into it. Without a last place, it's the first text that they see.
    fn start(&self, window: &Window) -> Option<(usize, usize)> {
        let find = |spot, text: &SharedString, twin: usize| {
            let same = self.told.iter().enumerate().filter(|(_, told)| told.spot == spot && told.text == *text);
            same.map(|(index, _)| index).nth(twin)
        };
        if let Some(current) = &self.current {
            let place = find(current.spot, &current.text, current.twin).map(|text| (text, current.start));
            return Some(place.unwrap_or((self.near, 0)));
        }
        let is_known = |spot, text: &SharedString| find(spot, text, 0).is_some();
        let seen = window.first_markable_text(is_known);
        Some(seen.and_then(|(spot, text)| find(spot, &text, 0)).map_or((0, 0), |text| (text, 0)))
    }

    // The first place that is there or further on.
    fn index_at(&self, text: usize, start: usize) -> Option<usize> {
        let needle = self.needle.as_ref()?;
        let place = self.told.get(text).and_then(|told| needle.find_in(&told.text).position(|it| it.start >= start));
        self.found.index_from(Place { text, nth: place.unwrap_or(usize::MAX) })
    }

    fn set_current(&mut self, index: Option<usize>) {
        let find = |index: usize| {
            let Place { text, nth } = self.found.place(index)?;
            let told = self.told.get(text)?;
            let start = self.needle.as_ref()?.find_in(&told.text).nth(nth)?.start;
            let twin = self.told[..text].iter().filter(|other| *other == told).count();
            Some((text, Current { spot: told.spot, text: told.text.clone(), twin, nth, start }))
        };
        let current = index.and_then(find);
        self.index = index.filter(|_| current.is_some());
        self.is_seen &= current.is_some();
        self.current = current.map(|(text, current)| {
            self.near = text;
            current
        });
    }

    fn mark(&self, window: &mut Window, cx: &Context<Self>) {
        let theme = cx.global::<Theme>();
        let marks = Marks::new(self.needle.clone(), self.found.clone(), self.current.clone(), theme);
        window.set_text_marks(Some(Rc::new(marks)));
    }

    pub fn step(&mut self, is_forward: bool, window: &mut Window, cx: &mut Context<Self>) {
        if !self.has_looked || self.search.is_some() {
            self.wanted = Some(is_forward);
            return;
        }
        let count = self.found.count();
        let is_at_end = self.index.is_none_or(|index| index + 1 == count);
        let next = match self.index {
            Some(index) if !self.is_seen && !is_in_view(window) => Some(index),
            _ if self.goes_on && is_forward => return,
            _ if is_forward && is_at_end && self.can_load() => return self.load_next(cx),
            Some(index) if is_forward => Some((index + 1) % count),
            Some(index) => Some((index + count - 1) % count),
            None => None,
        };
        self.goes_on = false;
        self.is_through = false;
        if next.is_some() {
            self.set_current(next);
            self.mark(window, cx);
            self.bring(window, cx);
        }
        self.describe(cx);
    }

    fn can_load(&self) -> bool {
        self.needle.is_some() && self.more != More::Nothing && !self.is_through
    }

    fn load_next(&mut self, cx: &mut Context<Self>) {
        if let Some(target) = self.target.clone() {
            self.goes_on = true;
            if self.more == More::Waiting {
                target.load_next(cx);
            }
            self.more = More::Loading;
            self.describe(cx);
        }
    }

    // Once the next page is there.
    fn go_on(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.more == More::Loading || !take(&mut self.goes_on) {
            return;
        }
        let next = if self.is_seen { self.index.map_or(0, |index| index + 1) } else { self.index.unwrap_or(0) };
        if next < self.found.count() {
            self.set_current(Some(next));
            self.mark(window, cx);
            self.bring(window, cx);
        } else {
            // With nothing found at all, there is nothing to start over with.
            self.is_through = self.found.count() > 0;
        }
    }

    fn bring(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.is_seen = true;
        self.start_reveal(window, cx);
    }

    fn describe(&mut self, cx: &mut Context<Self>) {
        let count = self.found.count();
        let so_far = if self.more == More::Nothing { "" } else { " so far" };
        let label = match self.index {
            _ if self.needle.is_none() => String::new(),
            _ if self.goes_on => "Loading more…".into(),
            Some(index) => format!("{} of {count}{so_far}", index + 1),
            None => format!("Not found{so_far}"),
        };
        if self.label != label {
            self.label = label.into();
        }
        cx.notify();
    }
}

fn is_in_view(window: &Window) -> bool {
    window.marked_text().is_some_and(|marked| !marked.bounds.intersect(&marked.clip).is_empty())
}

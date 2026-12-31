use std::sync::Arc;
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use wasmtime::ResourceLimiter;

use crate::bindings::cards::CardPlace;
use crate::bindings::picture::{Availability, WatchedArea};
use crate::bindings::types::{Caption, Card, Chapter, Marker, NowPlaying, Refusal, Request, Setting, Spot};
use crate::bindings::{
    cards, clock, control, log, markers, pages, picture, playing, settings, spots, store, types, web,
};
use crate::cards::{check, check_markers, check_time, invalid, slot_of};
use crate::limits::{CALLS, CARD_CHANGES, CARDS, CONTROLS, MEMORY, REFRESHES, TABLE_ENTRIES, WATCHES};
use crate::permissions::Slot;
use crate::picture::{Wanted, check as check_areas};
use crate::rate::Rate;
use crate::shared::{Ask, Shared, Shown, ShownCard};
use crate::spots::check as check_spots;
use crate::trouble::{Halt, Trouble};
use crate::web::Requests;

// What an extension's code reaches. Each function is linked only if the person allowed it.
pub struct State {
    pub shared: Arc<Shared>,
    pub deadline: Instant,
    pub memory: Memory,
    // The video that it last heard of. Markers that come too late would land on the next one.
    pub video: Option<String>,
    slots: Vec<Slot>,
    // Whether it has the function that takes them.
    takes_pictures: bool,
    requests: Option<Requests>,
    calls: Rate,
    card_changes: Rate,
    controls: Rate,
    refreshes: Rate,
    watches: Rate,
}

#[derive(Default)]
pub struct Memory {
    used: usize,
    pub was_refused: bool,
}

impl State {
    pub fn new(shared: Arc<Shared>, slots: Vec<Slot>, takes_pictures: bool, requests: Option<Requests>) -> Self {
        Self {
            shared,
            deadline: Instant::now(),
            memory: Memory::default(),
            video: None,
            slots,
            takes_pictures,
            requests,
            calls: Rate::new(CALLS),
            card_changes: Rate::new(CARD_CHANGES),
            controls: Rate::new(CONTROLS),
            refreshes: Rate::new(REFRESHES),
            watches: Rate::new(WATCHES),
        }
    }

    // Whether the call that runs may go on.
    pub fn check_time(&self) -> Result<(), Halt> {
        if self.shared.inbox.is_stopping() {
            return Err(Halt::Stopped);
        }
        if Instant::now() > self.deadline { Err(Halt::Trouble(Trouble::TooSlow)) } else { Ok(()) }
    }

    pub fn count_call(&mut self) -> Result<(), Halt> {
        if self.calls.take() { Ok(()) } else { Err(Halt::Trouble(Trouble::TooManyCalls)) }
    }

    fn control(&mut self, ask: Ask) -> Result<(), Refusal> {
        if self.controls.take() { self.shared.ask(ask) } else { Err(Refusal::TooOften) }
    }

    // Only for the video that it means.
    fn show_on_video(&mut self, change: impl FnOnce(&mut Shown)) -> Result<(), Refusal> {
        if !self.card_changes.take() {
            return Err(Refusal::TooOften);
        }
        let playing = self.shared.playing.lock();
        if playing.now.as_ref().map(|now| &now.video.id) == self.video.as_ref() {
            self.shared.shown.send_modify(change);
        }
        Ok(())
    }
}

impl types::Host for State {}

impl State {
    fn show_card(&mut self, mut card: Card, slot: Option<Slot>) -> Result<(), Refusal> {
        check(&mut card, &self.slots)?;
        if slot.is_some_and(|slot| !card.looks.iter().any(|look| slot_of(look) == slot)) {
            return Err(invalid("a card needs a look for the place that it goes to"));
        }
        if !self.card_changes.take() {
            return Err(Refusal::TooOften);
        }
        let mut outcome = Ok(());
        self.shared.shown.send_if_modified(|shown| {
            let place = shown.cards.iter().position(|known| known.card.id == card.id);
            match place {
                Some(place) if *shown.cards[place].card == card && shown.cards[place].slot == slot => return false,
                Some(place) => shown.cards[place] = ShownCard { card: Arc::new(card), slot },
                None if shown.cards.len() < CARDS => shown.cards.push(ShownCard { card: Arc::new(card), slot }),
                None => {
                    outcome = Err(Refusal::TooBig(format!("{CARDS} is the most cards at once")));
                    return false;
                }
            }
            true
        });
        outcome
    }
}

impl cards::Host for State {
    fn show(&mut self, card: Card) -> Result<(), Refusal> {
        self.show_card(card, None)
    }

    fn show_in(&mut self, card: Card, place: CardPlace) -> Result<(), Refusal> {
        let slot = match place {
            CardPlace::Beside => Slot::Beside,
            CardPlace::Corner => Slot::Video,
        };
        self.show_card(card, Some(slot))
    }

    fn hide(&mut self, id: String) {
        self.shared.shown.send_if_modified(|shown| {
            let before = shown.cards.len();
            shown.cards.retain(|shown| shown.card.id != id);
            shown.cards.len() != before
        });
    }
}

impl markers::Host for State {
    fn set(&mut self, mut list: Vec<Marker>) -> Result<(), Refusal> {
        check_markers(&mut list)?;
        self.show_on_video(|shown| shown.markers = list.into())
    }
}

impl spots::Host for State {
    fn set(&mut self, mut list: Vec<Spot>) -> Result<(), Refusal> {
        check_spots(&mut list)?;
        self.show_on_video(|shown| shown.spots = list.into())
    }
}

impl settings::Host for State {
    fn get(&mut self, id: String) -> Option<Setting> {
        self.shared.settings.lock().get(&id).cloned()
    }
}

impl store::Host for State {
    fn get(&mut self, key: String) -> Option<String> {
        self.shared.store.lock().get(&key).cloned()
    }

    fn set(&mut self, key: String, value: String) -> Result<(), Refusal> {
        self.shared.store.lock().set(key, value)
    }

    fn remove(&mut self, key: String) {
        self.shared.store.lock().remove(&key);
    }

    fn keys(&mut self) -> Vec<String> {
        self.shared.store.lock().keys().cloned().collect()
    }
}

impl clock::Host for State {
    fn now(&mut self) -> u64 {
        SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs()
    }
}

impl log::Host for State {
    fn write(&mut self, line: String) {
        self.shared.write_log(line);
    }
}

impl playing::Host for State {
    fn now(&mut self) -> Option<NowPlaying> {
        let now = self.shared.playing.lock().now.clone()?;
        Some(NowPlaying { position: self.shared.position(), ..now })
    }

    fn chapters(&mut self) -> Vec<Chapter> {
        self.shared.playing.lock().chapters.to_vec()
    }

    fn captions(&mut self) -> Option<Vec<Caption>> {
        let mut playing = self.shared.playing.lock();
        if let Some(captions) = &playing.captions {
            return Some(captions.to_vec());
        }
        if playing.now.is_some() && !playing.has_asked_for_captions {
            playing.has_asked_for_captions = self.shared.ask(Ask::Captions).is_ok();
        }
        None
    }

    fn description(&mut self) -> Option<String> {
        self.shared.playing.lock().description.as_deref().map(str::to_owned)
    }

    fn published(&mut self) -> Option<String> {
        self.shared.playing.lock().published.as_deref().map(str::to_owned)
    }
}

impl picture::Host for State {
    fn now(&mut self) -> Availability {
        *self.shared.availability.lock()
    }

    fn watch(&mut self, mut areas: Vec<WatchedArea>) -> Result<(), Refusal> {
        check_areas(&mut areas)?;
        if !self.takes_pictures {
            return Err(invalid("the code has no picture-hooks, so it couldn't see anything"));
        }
        if *self.shared.wanted.borrow().areas == *areas {
            return Ok(());
        }
        if !self.watches.take() {
            return Err(Refusal::TooOften);
        }
        self.shared.watch(Wanted::new(areas.into()));
        Ok(())
    }
}

impl web::Host for State {
    fn send(&mut self, request: Request) -> Result<u32, Refusal> {
        let requests = self.requests.as_mut().ok_or(Refusal::TooOften)?;
        requests.send(request, &self.shared)
    }
}

impl control::Host for State {
    fn play(&mut self) -> Result<(), Refusal> {
        self.control(Ask::Play)
    }

    fn pause(&mut self) -> Result<(), Refusal> {
        self.control(Ask::Pause)
    }

    fn seek(&mut self, position: f64) -> Result<(), Refusal> {
        check_time(position)?;
        self.control(Ask::Seek(position))
    }

    fn skip(&mut self) -> Result<(), Refusal> {
        self.control(Ask::Skip)
    }

    fn set_muted(&mut self, is_muted: bool) -> Result<(), Refusal> {
        self.control(Ask::SetMuted(is_muted))
    }
}

impl pages::Host for State {
    fn refresh(&mut self) -> Result<(), Refusal> {
        if self.refreshes.take() { self.shared.ask(Ask::RefreshPages) } else { Err(Refusal::TooOften) }
    }
}

impl ResourceLimiter for Memory {
    fn memory_growing(&mut self, current: usize, desired: usize, _most: Option<usize>) -> wasmtime::Result<bool> {
        let used = self.used.saturating_sub(current).saturating_add(desired);
        let fits = used <= MEMORY;
        if fits {
            self.used = used;
        }
        self.was_refused |= !fits;
        Ok(fits)
    }

    fn table_growing(&mut self, _current: usize, desired: usize, _most: Option<usize>) -> wasmtime::Result<bool> {
        Ok(desired <= TABLE_ENTRIES)
    }

    fn instances(&self) -> usize {
        20
    }

    fn tables(&self) -> usize {
        10
    }

    fn memories(&self) -> usize {
        4
    }
}

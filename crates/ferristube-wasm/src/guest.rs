use std::time::{Duration, Instant};

use wasmtime::component::Instance;
use wasmtime::{CallHook, Error, Result as WasmResult, Store, Trap, UpdateDeadline};

use crate::bindings::types::{Change, Decision, Event, ItemChange, PageItem, Place, Upcoming, Verdict};
use crate::bindings::{Extension, WithPageHooks, WithPictureHooks, WithPlaybackHooks};
use crate::cards::check_time;
use crate::engine::{Engine, Prepared};
use crate::inbox::PictureMail;
use crate::limits::{CALL, COPIED, LABEL, START};
use crate::state::State;
use crate::text::{clean, is_longer};
use crate::trouble::{Halt, Trouble};

// A started extension. After an error it can't be used any more.
pub struct Guest<'a> {
    engine: &'a Engine,
    store: Store<State>,
    extension: Extension,
    playback: Option<WithPlaybackHooks>,
    page: Option<WithPageHooks>,
    picture: Option<WithPictureHooks>,
}

impl<'a> Guest<'a> {
    pub fn start(engine: &'a Engine, prepared: &Prepared, state: State) -> Result<Self, Halt> {
        let mut store = Store::new(engine.wasmtime(), state);
        store.limiter(|state| &mut state.memory);
        store.set_hostcall_fuel(COPIED);
        store.epoch_deadline_callback(|store| {
            store.data().check_time()?;
            Ok(UpdateDeadline::Continue(1))
        });
        store.call_hook(|mut store, call| {
            if matches!(call, CallHook::CallingHost) {
                store.data_mut().count_call()?;
            }
            Ok(())
        });

        let (instance, extension) = limited(engine, &mut store, START, |store| {
            let instance = prepared.instance.instantiate(&mut *store)?;
            let extension = Extension::new(&mut *store, &instance)?;
            extension.ferristube_extension_events().call_start(&mut *store)?;
            Ok((instance, extension))
        })?;
        let playback = hooks(prepared.has_playback_hooks, &mut store, &instance, |store, instance| {
            WithPlaybackHooks::new(store, instance)
        })?;
        let page = hooks(prepared.has_page_hooks, &mut store, &instance, |store, instance| {
            WithPageHooks::new(store, instance)
        })?;
        let picture = hooks(prepared.has_picture_hooks, &mut store, &instance, |store, instance| {
            WithPictureHooks::new(store, instance)
        })?;
        Ok(Self { engine, store, extension, playback, page, picture })
    }

    pub fn see(&mut self, mail: &PictureMail) -> Result<(), Halt> {
        let Some(picture) = &self.picture else { return Ok(()) };
        let hooks = picture.ferristube_extension_picture_hooks();
        limited(self.engine, &mut self.store, CALL, |store| hooks.call_see(store, mail.cut_out, &mail.pixels))
    }

    pub fn tell(&mut self, event: &Event) -> Result<(), Halt> {
        if matches!(event, Event::PlayingChanged) {
            let state = self.store.data_mut();
            state.video = state.shared.playing.lock().now.as_ref().map(|now| now.video.id.clone());
        }
        let events = self.extension.ferristube_extension_events();
        limited(self.engine, &mut self.store, CALL, |store| events.call_handle(store, event))
    }

    pub fn before_play(&mut self, upcoming: &Upcoming) -> Result<Decision, Halt> {
        let Some(playback) = &self.playback else { return Ok(Decision::default()) };
        let hooks = playback.ferristube_extension_playback_hooks();
        let mut decision =
            limited(self.engine, &mut self.store, CALL, |store| hooks.call_before_play(store, upcoming))?;
        if matches!(&decision.verdict, Verdict::Replace(id) if !is_video_id(id)) {
            decision.verdict = Verdict::Play;
        }
        decision.start = decision.start.filter(|start| check_time(*start).is_ok());
        Ok(decision)
    }

    pub fn look_at(&mut self, place: Place, items: &[PageItem]) -> Result<Vec<ItemChange>, Halt> {
        let Some(page) = &self.page else { return Ok(Vec::new()) };
        let hooks = page.ferristube_extension_page_hooks();
        let mut changes = limited(self.engine, &mut self.store, CALL, |store| hooks.call_look_at(store, place, items))?;
        changes.retain_mut(|change| {
            let is_usable = match &mut change.change {
                Change::Hide => true,
                Change::Rename(text) | Change::Label(text) => {
                    clean(text);
                    !text.trim().is_empty() && !text.contains('\n') && !is_longer(text, LABEL)
                }
            };
            is_usable && usize::try_from(change.item).is_ok_and(|item| item < items.len())
        });
        Ok(changes)
    }
}

impl Default for Decision {
    fn default() -> Self {
        Self { verdict: Verdict::Play, start: None, is_muted: false }
    }
}

fn hooks<T>(
    has_them: bool,
    store: &mut Store<State>,
    instance: &Instance,
    find: impl FnOnce(&mut Store<State>, &Instance) -> WasmResult<T>,
) -> Result<Option<T>, Halt> {
    if !has_them {
        return Ok(None);
    }
    find(store, instance).map(Some).map_err(|error| halt(store, &error))
}

fn limited<T>(
    engine: &Engine,
    store: &mut Store<State>,
    time: Duration,
    call: impl FnOnce(&mut Store<State>) -> WasmResult<T>,
) -> Result<T, Halt> {
    let _watched = engine.watch();
    store.data_mut().deadline = Instant::now() + time * engine.slowness();
    store.set_epoch_deadline(1);
    call(store).map_err(|error| halt(store, &error))
}

fn halt(store: &Store<State>, error: &Error) -> Halt {
    let halt = if let Some(halt) = error.downcast_ref::<Halt>() {
        *halt
    } else if store.data().memory.was_refused {
        Halt::Trouble(Trouble::TooMuchMemory)
    } else {
        Halt::Trouble(match error.downcast_ref::<Trap>() {
            Some(Trap::HostcallFuelExhausted) => Trouble::TooMuchAtOnce,
            _ => Trouble::Crashed,
        })
    };
    if matches!(halt, Halt::Trouble(_)) {
        let shared = &store.data().shared;
        shared.write_log(format!("Stopped: {}", error.root_cause()));
        shared.write_log(format!("{error}"));
    }
    halt
}

fn is_video_id(id: &str) -> bool {
    id.len() == 11 && id.bytes().all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
}

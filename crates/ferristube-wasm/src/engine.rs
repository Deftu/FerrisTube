use std::sync::Arc;
use std::thread::{Builder, sleep};

use std::time::Duration;

use anyhow::{Context, Error, Result, anyhow, bail, ensure};
use parking_lot::{Condvar, Mutex};
use wasmtime::component::{Component, HasSelf, InstancePre, Linker};
use wasmtime::{Config, Engine as Wasmtime};

use crate::bindings::{
    ExtensionPre, WithPageHooksPre, WithPictureHooksPre, WithPlaybackHooksPre, cards, clock, control, log, markers,
    pages, picture, playing, settings, spots, store, types, web,
};
use crate::limits::{HOOK, TICK};
use crate::package::Package;
use crate::permissions::{Permissions, Slot};
use crate::state::State;

const INTERFACES: &str = "ferristube:extension/";
const INTERPRETER: &str = "pulley64";

// How the code of extensions runs. Not every system leaves an app the choice.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Machine {
    Computer,
    // Android's own runtime handles signals, so nothing else may. Every access to memory is checked by the code itself.
    Phone,
    // An iPhone doesn't let an app make machine code. Needs the feature `interpreter`.
    Interpreter,
}

pub struct Engine {
    wasmtime: Wasmtime,
    machine: Machine,
    ticker: Arc<Ticker>,
}

// Compiled, and linked to nothing but what it may use.
pub struct Prepared {
    pub instance: InstancePre<State>,
    pub has_playback_hooks: bool,
    pub has_page_hooks: bool,
    pub has_picture_hooks: bool,
}

// Moves the clock that calls are interrupted by, and only while there is one.
struct Ticker {
    calls: Mutex<Calls>,
    changed: Condvar,
}

#[derive(Default)]
struct Calls {
    running: usize,
    is_over: bool,
}

pub struct Watched<'a>(&'a Ticker);

impl Engine {
    pub fn new(machine: Machine) -> Result<Self> {
        let mut config = Config::new();
        config.epoch_interruption(true).wasm_memory64(false).wasm_multi_memory(false).wasm_relaxed_simd(false);
        if machine != Machine::Computer {
            config.signals_based_traps(false).native_unwind_info(false).memory_init_cow(false);
            // Without the guards, address space ahead of time is of no use, and a phone has little to give away.
            config.memory_reservation(0).memory_guard_size(0).memory_reservation_for_growth(1 << 20);
        }
        if machine == Machine::Interpreter {
            config.target(INTERPRETER).map_err(plain).context("finding the interpreter")?;
        }
        let wasmtime = Wasmtime::new(&config).map_err(plain).context("starting the engine")?;
        let ticker = Arc::new(Ticker { calls: Mutex::default(), changed: Condvar::new() });
        let (clock, engine) = (ticker.clone(), wasmtime.clone());
        Builder::new().name("extension clock".to_owned()).spawn(move || clock.run(&engine))?;
        Ok(Self { wasmtime, machine, ticker })
    }

    // How many times longer than on a computer a call may take.
    pub fn slowness(&self) -> u32 {
        match self.machine {
            Machine::Computer => 1,
            Machine::Phone => 2,
            Machine::Interpreter => 4,
        }
    }

    // How long a video waits for an answer.
    pub fn hook(&self) -> Duration {
        HOOK * self.slowness().min(3)
    }

    pub fn wasmtime(&self) -> &Wasmtime {
        &self.wasmtime
    }

    pub fn watch(&self) -> Watched<'_> {
        self.ticker.calls.lock().running += 1;
        self.ticker.changed.notify_one();
        Watched(&self.ticker)
    }

    // Slow: it compiles the code.
    pub fn prepare(&self, package: &Package) -> Result<Prepared> {
        let component = Component::from_binary(&self.wasmtime, &package.code)
            .map_err(plain)
            .context("its code is damaged, or isn't a WebAssembly component")?;
        let permissions = &package.manifest.permissions;
        self.check_imports(&component, permissions)?;

        let linker = self.linker(permissions).map_err(plain).context("linking the interface")?;
        let instance = linker
            .instantiate_pre(&component)
            .map_err(plain)
            .context("its code uses the interface in a way that doesn't fit")?;
        ExtensionPre::new(instance.clone()).map_err(plain).context("its code can't be started")?;

        let exports = |name: &str| {
            let component = component.component_type();
            component.exports(&self.wasmtime).any(|(export, _)| interface(export).is_some_and(|(it, _)| it == name))
        };
        let (has_playback_hooks, has_page_hooks) = (exports("playback-hooks"), exports("page-hooks"));
        if has_playback_hooks {
            ensure!(permissions.control, "it wants to control what plays, but its manifest doesn't ask for it");
            WithPlaybackHooksPre::new(instance.clone()).map_err(plain)?;
        }
        if has_page_hooks {
            ensure!(permissions.pages, "it wants to change pages, but its manifest doesn't ask for it");
            WithPageHooksPre::new(instance.clone()).map_err(plain)?;
        }
        let has_picture_hooks = exports("picture-hooks");
        if has_picture_hooks {
            ensure!(permissions.picture, "it wants to see the video, but its manifest doesn't ask for \"picture\"");
            WithPictureHooksPre::new(instance.clone()).map_err(plain)?;
        }
        Ok(Prepared { instance, has_playback_hooks, has_page_hooks, has_picture_hooks })
    }

    // Only for a better message. What it may not use isn't linked, so it could never start.
    fn check_imports(&self, component: &Component, permissions: &Permissions) -> Result<()> {
        for (import, _) in component.component_type().imports(&self.wasmtime) {
            let Some((name, version)) = interface(import) else {
                bail!("it needs something that extensions can't have: {import}")
            };
            let is_allowed = match name {
                "types" | "cards" | "settings" | "store" | "clock" | "log" => true,
                "playing" => permissions.playing,
                "picture" => permissions.picture,
                "spots" => permissions.playing && permissions.slots.contains(&Slot::Video),
                "markers" => permissions.playing && permissions.slots.contains(&Slot::Bar),
                "web" => !permissions.sites.is_empty(),
                "control" => permissions.control,
                "pages" => permissions.pages,
                _ => bail!("it needs a newer FerrisTube, for {name}@{version}"),
            };
            ensure!(is_allowed, "its code uses \"{name}\", but its manifest doesn't ask for it");
        }
        Ok(())
    }

    fn linker(&self, permissions: &Permissions) -> wasmtime::Result<Linker<State>> {
        let mut linker = Linker::new(&self.wasmtime);
        let state: fn(&mut State) -> &mut State = |state| state;
        types::add_to_linker::<_, HasSelf<State>>(&mut linker, state)?;
        cards::add_to_linker::<_, HasSelf<State>>(&mut linker, state)?;
        settings::add_to_linker::<_, HasSelf<State>>(&mut linker, state)?;
        store::add_to_linker::<_, HasSelf<State>>(&mut linker, state)?;
        clock::add_to_linker::<_, HasSelf<State>>(&mut linker, state)?;
        log::add_to_linker::<_, HasSelf<State>>(&mut linker, state)?;
        if permissions.playing {
            playing::add_to_linker::<_, HasSelf<State>>(&mut linker, state)?;
            if permissions.slots.contains(&Slot::Video) {
                spots::add_to_linker::<_, HasSelf<State>>(&mut linker, state)?;
            }
            if permissions.slots.contains(&Slot::Bar) {
                markers::add_to_linker::<_, HasSelf<State>>(&mut linker, state)?;
            }
        }
        if permissions.picture {
            picture::add_to_linker::<_, HasSelf<State>>(&mut linker, state)?;
        }
        if !permissions.sites.is_empty() {
            web::add_to_linker::<_, HasSelf<State>>(&mut linker, state)?;
        }
        if permissions.control {
            control::add_to_linker::<_, HasSelf<State>>(&mut linker, state)?;
        }
        if permissions.pages {
            pages::add_to_linker::<_, HasSelf<State>>(&mut linker, state)?;
        }
        Ok(linker)
    }
}

impl Drop for Engine {
    fn drop(&mut self) {
        self.ticker.calls.lock().is_over = true;
        self.ticker.changed.notify_one();
    }
}

impl Ticker {
    fn run(&self, engine: &Wasmtime) {
        loop {
            let mut calls = self.calls.lock();
            self.changed.wait_while(&mut calls, |calls| calls.running == 0 && !calls.is_over);
            if calls.is_over {
                return;
            }
            drop(calls);
            sleep(TICK);
            engine.increment_epoch();
        }
    }
}

impl Drop for Watched<'_> {
    fn drop(&mut self) {
        self.0.calls.lock().running -= 1;
    }
}

// Wasmtime has an error type of its own.
fn plain(error: wasmtime::Error) -> Error {
    anyhow!("{error:#}")
}

// The name and the version of one of FerrisTube's own interfaces.
fn interface(name: &str) -> Option<(&str, &str)> {
    name.strip_prefix(INTERFACES)?.split_once('@')
}

use std::collections::BTreeMap;
use std::sync::Arc;
use std::thread::Builder;

use anyhow::Result;
use ferristube_extension::Value;
use reqwest::ClientBuilder;
use tokio::runtime::Handle;
use tokio::sync::mpsc::{Receiver, channel};

use crate::engine::{Engine, Machine};
use crate::library::Installed;
use crate::package::Package;
use crate::running::Running;
use crate::settings::values;
use crate::shared::{Ask, Shared};
use crate::store::Store;
use crate::worker::Worker;

const ASKS: usize = 16;

// Runs extensions. Make one when the first extension is switched on, because the engine takes a moment.
pub struct Host {
    engine: Arc<Engine>,
    runtime: Handle,
    client: fn() -> ClientBuilder,
}

impl Host {
    // The clients that extensions connect with are built from `client`. The limits are added here.
    pub fn new(runtime: Handle, client: fn() -> ClientBuilder) -> Result<Self> {
        Self::on(Machine::Computer, runtime, client)
    }

    pub fn on(machine: Machine, runtime: Handle, client: fn() -> ClientBuilder) -> Result<Self> {
        Ok(Self { engine: Arc::new(Engine::new(machine)?), runtime, client })
    }

    // Whether the code fits the interface and what the manifest asks for. Runs none of it, but takes a while.
    pub fn check(&self, package: &Package) -> Result<()> {
        self.engine.prepare(package).map(drop)
    }

    // Reads its store from disk, so not for the thread that draws.
    pub fn start(
        &self,
        installed: &Installed,
        saved: &BTreeMap<String, Value>,
        secrets: &BTreeMap<String, String>,
    ) -> Result<(Running, Receiver<Ask>)> {
        let manifest = installed.package.manifest.clone();
        let (asks, receiver) = channel(ASKS);
        let settings = values(&manifest.settings, saved, secrets);
        let shared = Arc::new(Shared::new(Store::open(installed.store_path()), settings, asks));
        let worker = Worker {
            engine: self.engine.clone(),
            package: installed.package.clone(),
            client: self.client,
            runtime: self.runtime.clone(),
            shared: shared.clone(),
        };
        let thread = Builder::new().name(format!("extension {}", manifest.id)).spawn(move || worker.run())?;
        Ok((Running::new(manifest, shared, self.runtime.clone(), self.engine.hook(), thread), receiver))
    }
}

use std::sync::Arc;

use anyhow::Result;
use ferristube_phone_sys::MAY_COMPILE;
use ferristube_wasm::{Host, Machine};
use parking_lot::Mutex;
use reqwest::{Client, ClientBuilder};
use tokio::runtime::Handle;

const NAME: &str = concat!("FerrisTube/", env!("CARGO_PKG_VERSION"));

// Made when the first extension needs it, because it takes a moment and nobody without extensions should pay for it.
#[derive(Clone)]
pub struct Engine {
    runtime: Handle,
    host: Arc<Mutex<Option<Arc<Host>>>>,
}

impl Engine {
    pub fn new(runtime: Handle) -> Self {
        Self { runtime, host: Arc::default() }
    }

    // Not for the thread that draws.
    pub fn host(&self) -> Result<Arc<Host>> {
        let mut host = self.host.lock();
        if let Some(host) = &*host {
            return Ok(host.clone());
        }
        let machine = if MAY_COMPILE { Machine::Phone } else { Machine::Interpreter };
        let new = Arc::new(Host::on(machine, self.runtime.clone(), client)?);
        *host = Some(new.clone());
        Ok(new)
    }
}

// Shares nothing with the one for YouTube.
fn client() -> ClientBuilder {
    Client::builder().user_agent(NAME)
}

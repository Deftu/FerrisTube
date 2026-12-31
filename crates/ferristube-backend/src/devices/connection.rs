use std::net::Ipv4Addr;
use std::sync::Arc;

use anyhow::Result;
use ferristube_link::{Abilities, Event, Link, Neighbourhood, Settings, Store};
use gpui::{Context, Global, Task};
use tokio::sync::mpsc::Receiver;

use crate::backend::Backend;

// What the link stands on. Tests put something else in its place.
#[derive(Clone)]
pub struct Setup {
    pub store: Arc<dyn Store>,
    pub neighbourhood: Arc<dyn Neighbourhood>,
    pub only_on: Option<Ipv4Addr>,
}

impl Global for Setup {}

// Runs the link as long as the task is kept. `on_start` gets nothing if the list of paired devices can't be read.
pub fn start_link<T: 'static>(
    backend: &Backend,
    setup: &Setup,
    name: String,
    abilities: Abilities,
    on_start: fn(&mut T, Option<Link>, &mut Context<T>),
    on_event: fn(&mut T, Event, &mut Context<T>),
    cx: &Context<T>,
) -> Task<()> {
    let settings = Settings {
        name,
        abilities,
        relays: Vec::new(),
        only_on: setup.only_on,
        neighbourhood: setup.neighbourhood.clone(),
        // A phone may be on mobile data, and has to say first that it isn't.
        is_resting: !abilities.answers,
    };
    let store = setup.store.clone();
    let link = backend.run(async move { Link::start(store, settings).await });
    cx.spawn(async move |this, cx| {
        let link: Result<(Link, Receiver<Event>)> = link.await;
        let (link, mut events) = match link {
            Ok((link, events)) => (link, events),
            Err(error) => {
                log::error!("the paired devices didn't load: {error:#}");
                let _ = this.update(cx, |this, cx| on_start(this, None, cx));
                return;
            }
        };
        let _ = this.update(cx, |this, cx| on_start(this, Some(link), cx));
        while let Some(event) = events.recv().await {
            if this.update(cx, |this, cx| on_event(this, event, cx)).is_err() {
                break;
            }
        }
    })
}

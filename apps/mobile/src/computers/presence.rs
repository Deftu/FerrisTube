use std::mem::replace;
use std::sync::Arc;

use ferristube_phone_sys::local_networks;
use futures::StreamExt;
use gpui::{Context, Task};

use super::{Computers, Help, Pairing};

// When the phone is there for the computers: while somebody looks at the app, and while it plays all the same. Otherwise
// it lets go at once, and costs no battery.
pub struct Presence {
    is_on_screen: bool,
    plays_unseen: bool,
    // Nothing goes out to mobile data.
    is_on_network: bool,
    is_resting: bool,
    // Whether others nearby are being looked for right now, to pair with.
    is_looking: bool,
    _networks: Task<()>,
}

impl Presence {
    pub fn is_on_screen(&self) -> bool {
        self.is_on_screen
    }

    pub fn is_on_network(&self) -> bool {
        self.is_on_network
    }

    pub fn new(cx: &Context<Computers>) -> Self {
        let mut networks = local_networks();
        let networks = cx.spawn(async move |this, cx| {
            // The first answer is no news, as the link rests until then.
            let mut is_news = false;
            while let Some(is_on_network) = networks.next().await {
                let known = this.update(cx, |this, cx| this.on_network(is_on_network, is_news, cx));
                is_news = true;
                if known.is_err() {
                    return;
                }
            }
        });
        Self {
            is_on_screen: true,
            plays_unseen: false,
            is_on_network: false,
            is_resting: true,
            is_looking: false,
            _networks: networks,
        }
    }
}

impl Computers {
    pub fn set_on_screen(&mut self, is_on_screen: bool, cx: &mut Context<Self>) {
        self.presence.is_on_screen = is_on_screen;
        if let Some(link) = &self.link {
            link.set_unseen(!is_on_screen);
        }
        self.settle_presence();
        self.settle_search(cx);
        self.settle_tv(cx);
    }

    pub fn set_plays_unseen(&mut self, plays_unseen: bool) {
        if self.presence.plays_unseen != plays_unseen {
            self.presence.plays_unseen = plays_unseen;
            self.settle_presence();
        }
    }

    fn on_network(&mut self, is_on_network: bool, is_news: bool, cx: &mut Context<Self>) {
        self.presence.is_on_network = is_on_network;
        let was_resting = self.presence.is_resting;
        self.settle_presence();
        if let Some(link) = self.link.as_ref().filter(|_| is_news && !was_resting && !self.presence.is_resting) {
            link.wake();
        }
        self.settle_search(cx);
        if is_news {
            self.renew_tv();
        }
    }

    // While two devices are busy with each other, neither may just go.
    fn is_busy(&self) -> bool {
        let is_pairing = matches!(self.pairing, Pairing::Calling | Pairing::Compare { .. } | Pairing::Await(_));
        is_pairing || !matches!(self.help, Help::None | Help::Ended(_)) || self.moving.is_some()
    }

    pub(super) fn settle_presence(&mut self) {
        let presence = &self.presence;
        let is_wanted = presence.is_on_screen || presence.plays_unseen || self.is_busy();
        let is_resting = !(is_wanted && presence.is_on_network);
        if let Some(link) = self.link.as_ref().filter(|_| is_resting != presence.is_resting) {
            link.set_resting(is_resting);
            self.presence.is_resting = is_resting;
        }
        self.settle_looking();
    }

    // Only while the person sees the page for it. A pairing that has begun ends by itself.
    fn settle_looking(&mut self) {
        let Some(link) = self.link.as_ref().filter(|_| self.pairing == Pairing::None) else { return };
        let is_seen = self.presence.is_on_screen && !self.presence.is_resting;
        let is_wanted = self.looks_around && is_seen;
        if replace(&mut self.presence.is_looking, is_wanted) == is_wanted {
            return;
        }
        if is_wanted {
            link.open_pairing();
        } else {
            link.stop_pairing();
            self.nearby = Arc::new([]);
        }
    }

    // What was open for it is closed by now.
    pub(super) fn end_looking(&mut self) {
        self.presence.is_looking = false;
        self.nearby = Arc::new([]);
    }
}

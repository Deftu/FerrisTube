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
    _networks: Task<()>,
}

impl Presence {
    pub fn new(cx: &Context<Computers>) -> Self {
        let mut networks = local_networks();
        let networks = cx.spawn(async move |this, cx| {
            // The first answer is only news if there's no network, as the link has just begun.
            let mut is_news = false;
            while let Some(is_on_network) = networks.next().await {
                let known = this.update(cx, |this, _| this.on_network(is_on_network, is_news));
                is_news = true;
                if known.is_err() {
                    return;
                }
            }
        });
        Self { is_on_screen: true, plays_unseen: false, is_on_network: true, is_resting: false, _networks: networks }
    }
}

impl Computers {
    pub fn set_on_screen(&mut self, is_on_screen: bool) {
        self.presence.is_on_screen = is_on_screen;
        self.settle_presence();
    }

    pub fn set_plays_unseen(&mut self, plays_unseen: bool) {
        if self.presence.plays_unseen != plays_unseen {
            self.presence.plays_unseen = plays_unseen;
            self.settle_presence();
        }
    }

    fn on_network(&mut self, is_on_network: bool, is_news: bool) {
        self.presence.is_on_network = is_on_network;
        let was_resting = self.presence.is_resting;
        self.settle_presence();
        if let Some(link) = self.link.as_ref().filter(|_| is_news && !was_resting && !self.presence.is_resting) {
            link.wake();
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
        let Some(link) = self.link.as_ref().filter(|_| is_resting != presence.is_resting) else { return };
        link.set_resting(is_resting);
        self.presence.is_resting = is_resting;
    }
}

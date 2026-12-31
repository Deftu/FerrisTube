use ferristube_backend::Rows;
use gpui::{Context, Subscription};

use super::Player;
use crate::connection::Connection;

// Which quality fits the connection. One that the person picked by hand for this video wins.
pub struct Allowed {
    // What the video goes by now. Nothing means Auto.
    quality: Option<u32>,
    // As the menu has it, so there can be Auto in it as well.
    pub picked: Option<Option<String>>,
    _connection: Subscription,
}

impl Allowed {
    pub fn new(cx: &mut Context<Player>) -> Self {
        Self { quality: None, picked: None, _connection: cx.observe_global::<Connection>(Player::follow_allowed) }
    }
}

impl Player {
    pub(super) fn allowed_rows(&mut self, cx: &Context<Self>) -> Rows {
        self.allowed.quality = Connection::quality(cx);
        self.allowed.quality.map_or(Rows::Shown(self.rows), Rows::Chosen)
    }

    // The video has just been opened with what was allowed when it began to load.
    pub(super) fn start_quality(&mut self, cx: &mut Context<Self>) {
        // One that was chosen for all videos stays, where Auto would look for a better one.
        if let Some(content) = self.content.as_mut().filter(|_| self.allowed.quality.is_some()) {
            content.qualities.shown.choice = Some(content.qualities.shown.format.label.clone());
        }
        match self.allowed.picked.clone() {
            Some(choice) => self.set_quality(choice, cx),
            None => self.follow_allowed(cx),
        }
    }

    // The phone has another connection, or the person has changed what it may cost.
    pub(super) fn follow_allowed(&mut self, cx: &mut Context<Self>) {
        self.unseen.try_soon();
        let quality = Connection::quality(cx);
        let Some(content) = self.content.as_ref().filter(|content| content.saved.is_none()) else { return };
        if self.allowed.quality == quality {
            return;
        }
        self.allowed.quality = quality;
        if self.allowed.picked.is_some() {
            return;
        }
        let rows = quality.map_or(Rows::Shown(self.rows), Rows::Chosen).of(&content.found);
        let Some(format) = self.hdr.best(&content.found, rows).cloned() else { return };
        let choice = quality.map(|_| format.label.clone());
        self.switch_to(format, choice, cx);
    }
}

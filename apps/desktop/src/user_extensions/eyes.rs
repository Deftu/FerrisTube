use std::sync::{Arc, Weak};
use std::time::Duration;

use ferristube_backend::Screen;
use ferristube_player::{CAN_WATCH, CutCause, CutOut, CutOutSink, Viewer, WatchedArea};
use ferristube_wasm::{Availability, Cause, WatchedArea as WantedArea, Watching};
use gpui::App;

use super::hearing::sees_private;
use super::{Runs, UserExtensions};
use crate::player::Sight;

// Which video the extensions see right now.
#[derive(Default)]
pub struct Eyes {
    screen: Weak<Screen>,
    viewers: Vec<(u64, Viewer)>,
}

impl Eyes {
    pub fn close(&mut self) {
        if !self.viewers.is_empty() {
            self.viewers.clear();
            self.show();
        }
    }

    fn show(&self) {
        if let Some(screen) = self.screen.upgrade() {
            screen.playback.show_to(self.viewers.iter().map(|(_, viewer)| viewer.clone()).collect());
        }
    }
}

// Passes what the player cuts out to one extension.
struct ToExtension(Watching);

impl CutOutSink for ToExtension {
    fn take(&self, cut_out: CutOut<'_>) {
        let cause = match cut_out.cause {
            CutCause::First => Cause::First,
            CutCause::Changed => Cause::Changed,
            CutCause::Again => Cause::Again,
        };
        self.0.show(cut_out.area, cause, cut_out.time, cut_out.pixels);
    }
}

impl UserExtensions {
    // Runs with everything that the player draws, so it only looks at what has changed.
    pub(super) fn see(&mut self, sight: &Sight, cx: &App) {
        let all = self.all.iter().filter(|extension| extension.manifest.permissions.picture);
        for extension in all.clone() {
            let Some(runs) = &extension.runs else { continue };
            let is_allowed = runs.told.is_some() && (sight.is_public || sees_private(&extension.id, cx));
            let availability = match (sight.availability, is_allowed) {
                (availability, true) => availability,
                (_, false) if !CAN_WATCH => Availability::Unsupported,
                (_, false) => Availability::Nothing,
            };
            runs.running.set_availability(availability);
        }

        let running = || all.clone().filter_map(|extension| extension.runs.as_ref());
        let sees =
            |runs: &&Runs| runs.running.availability() == Availability::Ready && runs.running.watched_revision() != 0;
        let screen = sight.screen.filter(|_| running().any(|runs| sees(&runs)));
        let Some(screen) = screen else { return self.eyes.close() };
        let is_same_screen = self.eyes.screen.as_ptr() == Arc::as_ptr(screen);
        let revisions = running().filter(sees).map(|runs| runs.running.watched_revision());
        if is_same_screen && revisions.eq(self.eyes.viewers.iter().map(|(revision, _)| *revision)) {
            return;
        }
        let mut old = Vec::new();
        if is_same_screen {
            old.append(&mut self.eyes.viewers);
        }
        // The ones that go on as before stay the same, so that the player doesn't start anew with them.
        let viewers = running().filter(sees).map(|runs| {
            let revision = runs.running.watched_revision();
            let known = old.iter().find(|(known, _)| *known == revision);
            known.cloned().unwrap_or_else(|| (revision, viewer(runs.running.watching())))
        });
        let viewers = viewers.collect();
        self.eyes.close();
        self.eyes = Eyes { screen: Arc::downgrade(screen), viewers };
        self.eyes.show();
    }
}

fn viewer(watching: Watching) -> Viewer {
    let areas = watching.areas().iter().map(watched).collect();
    Viewer { areas, sink: Arc::new(ToExtension(watching)) }
}

fn watched(area: &WantedArea) -> WatchedArea {
    let place = area.area;
    WatchedArea {
        place: [place.x, place.y, place.width, place.height].map(|share| share as f32),
        size: [area.columns, area.rows],
        threshold: area.threshold as f32,
        pause: Duration::from_secs_f64(area.pause),
        again: area.again.map(Duration::from_secs_f64),
    }
}

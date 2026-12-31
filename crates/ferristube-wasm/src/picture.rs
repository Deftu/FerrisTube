use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use crate::bindings::picture::{Cause, CutOut, WatchedArea};
use crate::bindings::types::Area;
use crate::cards::{Checked, at_most, invalid};
use crate::limits::{CUT_OUT_SIDE, LONGEST_AGAIN, LONGEST_PAUSE, SHORTEST_PAUSE, WATCHED_AREAS};
use crate::shared::Shared;

// What adding up shares can be off by.
const SLACK: f64 = 1e-6;

// No two are the same, also of different extensions.
static NEXT_REVISION: AtomicU64 = AtomicU64::new(1);

// The areas that an extension wants to see.
#[derive(Clone, Default)]
pub struct Wanted {
    pub revision: u64,
    pub areas: Arc<[WatchedArea]>,
}

impl Wanted {
    // The same areas are wanted anew for another video.
    pub fn new(areas: Arc<[WatchedArea]>) -> Self {
        Self { revision: NEXT_REVISION.fetch_add(1, Ordering::Relaxed), areas }
    }
}

// Passes cut-outs on to one extension, from any thread. Only for as long as it wants these areas, and for one video.
pub struct Watching {
    wanted: Wanted,
    shared: Arc<Shared>,
}

impl Watching {
    pub(crate) fn new(wanted: Wanted, shared: Arc<Shared>) -> Self {
        Self { wanted, shared }
    }

    pub fn revision(&self) -> u64 {
        self.wanted.revision
    }

    pub fn areas(&self) -> &[WatchedArea] {
        &self.wanted.areas
    }

    // `index` is the place of the area in the list. Copies the pixels and never waits for the extension.
    pub fn show(&self, index: usize, cause: Cause, time: f64, pixels: &[u8]) {
        if let Some(&WatchedArea { id, area, columns, rows, .. }) = self.wanted.areas.get(index) {
            let cut_out = CutOut { id, cause, time, area, columns, rows };
            self.shared.inbox.show(self.wanted.revision, cut_out, pixels);
        }
    }
}

pub fn check(areas: &mut [WatchedArea]) -> Checked {
    at_most(areas.len(), WATCHED_AREAS, "areas to watch")?;
    let mut covered = 0.0;
    for index in 0..areas.len() {
        let (before, rest) = areas.split_at_mut(index);
        let WatchedArea { id, area, columns, rows, threshold, pause, again } = &mut rest[0];
        if before.iter().any(|other| other.id == *id) {
            return Err(invalid("two areas to watch have the same id"));
        }
        let Area { x, y, width, height } = *area;
        let fits = |start: f64, length: f64| start >= -SLACK && length > 0.0 && start + length <= 1.0 + SLACK;
        // Also false for what isn't a number.
        if !(fits(x, width) && fits(y, height)) {
            return Err(invalid("an area to watch has to be inside the picture, with shares from 0 to 1"));
        }
        (area.x, area.y) = (x.max(0.0), y.max(0.0));
        (area.width, area.height) = (width.min(1.0 - area.x), height.min(1.0 - area.y));
        covered += area.width * area.height;
        if *columns == 0 || *rows == 0 {
            return Err(invalid("a cut-out needs at least one column and one row"));
        }
        at_most((*columns).max(*rows) as usize, CUT_OUT_SIDE, "pixels on a side of a cut-out")?;
        if !(0.0..=255.0).contains(threshold) {
            return Err(invalid("a threshold has to be from 0 to 255"));
        }
        if !(SHORTEST_PAUSE..=LONGEST_PAUSE).contains(pause) {
            return Err(invalid(&format!("a pause has to be from {SHORTEST_PAUSE} to {LONGEST_PAUSE} seconds")));
        }
        if again.is_some_and(|again| !(0.0..=LONGEST_AGAIN).contains(&again)) {
            return Err(invalid(&format!("the second cut-out has to come within {LONGEST_AGAIN} second")));
        }
    }
    if covered > 1.0 + SLACK {
        return Err(invalid("all areas to watch can only be as large as the picture together"));
    }
    Ok(())
}

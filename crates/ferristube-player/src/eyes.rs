use std::mem::take;
use std::sync::Arc;
use std::thread::sleep;
use std::time::{Duration, Instant};

use ferristube_video_sys::{Colors, Gpu, Looks, Watch, Watcher};

// How long the last cut-outs may take once there are no more pictures.
const PATIENCE: Duration = Duration::from_millis(50);
const CHECK: Duration = Duration::from_millis(2);

// Whoever watches the pictures of one track, on the thread that decodes them.
pub struct Eyes {
    watch: Arc<Watch>,
    // Of what is watched, when `watchers` were made for it.
    revision: u64,
    watchers: Vec<Watcher>,
}

impl Eyes {
    pub fn new(watch: Arc<Watch>) -> Self {
        Self { watch, revision: 0, watchers: Vec::new() }
    }

    // Whether nobody watches, and nobody wants to. Asked for every picture.
    pub fn are_closed(&self) -> bool {
        self.watchers.is_empty() && self.watch.revision() == self.revision
    }

    pub fn follow(&mut self, gpu: &Gpu) {
        if self.watch.revision() == self.revision {
            return;
        }
        let (revision, viewers) = self.watch.viewers();
        self.revision = revision;
        let mut old = take(&mut self.watchers);
        if self.watch.has_failed() {
            return;
        }
        // The ones that go on as before mustn't lose what they know.
        let (kept, changed): (Vec<_>, Vec<_>) =
            viewers.iter().partition(|viewer| old.iter().any(|old| old.viewer().is_same(viewer)));
        for viewer in kept {
            if let Some(at) = old.iter().position(|old| old.viewer().is_same(viewer)) {
                self.watchers.push(old.swap_remove(at));
            }
        }
        for viewer in changed {
            let made = match old.iter_mut().position(|old| old.change(viewer)) {
                Some(at) => Ok(old.swap_remove(at)),
                None => Watcher::new(gpu, viewer.clone()),
            };
            match made {
                Ok(watcher) => self.watchers.push(watcher),
                Err(error) if gpu.is_lost() => log::warn!("nobody watches the picture for now: {error:#}"),
                Err(error) => {
                    log::warn!("the picture can't be watched: {error:#}");
                    self.watch.fail();
                }
            }
        }
    }

    // Whether some watchers may have nobody left. While the video is paused, no picture brings that up.
    pub fn may_let_go(&self) -> bool {
        !self.watchers.is_empty() && self.watch.revision() != self.revision
    }

    pub fn let_go(&mut self) {
        let (_, viewers) = self.watch.viewers();
        self.watchers.retain(|watcher| viewers.iter().any(|viewer| watcher.viewer().is_same(viewer)));
    }

    pub fn looks(&mut self, time: f64, colors: Colors, size: [u32; 2]) -> Option<Looks<'_>> {
        (!self.watchers.is_empty()).then(|| Looks { watchers: &mut self.watchers, time, colors, size })
    }

    // Passes on what is ready. Never waits.
    pub fn collect(&mut self) {
        let watch = &self.watch;
        self.watchers.retain_mut(|watcher| {
            let Err(error) = watcher.collect() else { return true };
            // On a new device it goes on.
            if !watcher.is_lost() {
                log::warn!("watching the picture: {error:#}");
                watch.fail();
            }
            false
        });
    }

    pub fn are_busy(&self) -> bool {
        self.watchers.iter().any(Watcher::is_busy)
    }

    // The next picture comes from somewhere else in the video.
    pub fn forget(&mut self) {
        self.watchers.iter_mut().for_each(Watcher::forget);
    }

    // After the last picture, which nobody would collect otherwise.
    pub fn finish(&mut self) {
        let started = Instant::now();
        while self.are_busy() && started.elapsed() < PATIENCE {
            sleep(CHECK);
            self.collect();
        }
        self.close();
    }

    // With the graphics device that they belong to, or because there is nothing more to see. The next picture brings
    // them back.
    pub fn close(&mut self) {
        (self.watchers, self.revision) = (Vec::new(), 0);
    }
}

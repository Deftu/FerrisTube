use std::io::{Error, ErrorKind};
use std::thread::sleep;
use std::time::Duration;

use crate::find::{Found, Listings};
use crate::left::{Left, Thing, Why};
use crate::listing::{Kind, Listing, Step};

// For everything that another program has open, together.
const PATIENCE: Duration = Duration::from_secs(10);
const RETRY: Duration = Duration::from_millis(200);
// Deleting takes time for each file, however small it is.
const WEIGHT: u64 = 1 << 20;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct What {
    pub settings: bool,
    pub videos: bool,
    pub rest: bool,
}

impl What {
    pub const NOTHING: Self = Self { settings: false, videos: false, rest: false };
}

struct Sweep<'a> {
    left: Vec<Left>,
    patience: Duration,
    done: u64,
    all: u64,
    // Hears of each change right before it, as a part of 1.
    progress: &'a mut dyn FnMut(f32),
}

impl Found {
    // Blocks. Goes on after something that can't be deleted, and returns everything that stays. Can be called again, also
    // after the program was stopped in the middle: what tells where the videos are goes last.
    pub fn delete(&self, what: What, progress: &mut dyn FnMut(f32)) -> Vec<Left> {
        let Listings { mut videos, mut rest, settings } = self.list(what);
        let (mut left, mut locks) = (Vec::new(), Vec::new());
        for root in &self.roots {
            let known = self.videos.iter().find(|videos| videos.folder == root.folder);
            let stays = |why| {
                let (bytes, count) = known.map_or((0, 1), |known| (known.bytes, known.count.max(1)));
                Left { what: Thing::Path(root.folder.clone()), bytes, count, why }
            };
            if let Some(why) = root.stays(&self.places) {
                left.extend(what.videos.then(|| stays(why)));
                continue;
            }
            let (mut those, mut beside) = (Listing::default(), Listing::default());
            let has_videos = root.list(&mut those, &mut beside) > 0;
            // Without videos, the rest of the folder comes back by itself.
            if !(what.videos || (what.rest && !has_videos)) {
                continue;
            }
            let Ok(lock) = root.lock() else {
                left.push(stays(Why::Open));
                continue;
            };
            locks.push(lock);
            if !what.videos {
                those.left.clear();
            }
            videos.append(those);
            rest.append(beside);
        }

        let all = [&videos, &rest, &settings].map(|list| list.bytes() + WEIGHT * list.steps.len() as u64);
        let mut sweep = Sweep { left, patience: PATIENCE, done: 0, all: all.iter().sum::<u64>().max(1), progress };
        sweep.run(videos);
        drop(locks);
        sweep.run(rest);
        if what.settings {
            self.forget_sign_ins(&mut sweep);
            sweep.run(settings);
        }
        if what != What::NOTHING {
            (sweep.progress)(1.0);
            for own in [&self.places.cache, &self.places.data, &self.places.config] {
                own.remove_if_empty();
            }
        }
        sweep.left
    }

    fn forget_sign_ins(&self, sweep: &mut Sweep) {
        sweep.tell();
        let vault = &self.places.vault;
        if let Err(error) = vault.clear() {
            log::error!("deleting the sign-ins: {error:#}");
            let count = vault.count().map_or(1, |count| count as u32);
            sweep.left.push(Left { what: Thing::SignIns, bytes: 0, count, why: Why::Refused });
        }
    }
}

impl Sweep<'_> {
    fn tell(&mut self) {
        (self.progress)((self.done as f64 / self.all as f64) as f32);
    }

    fn run(&mut self, list: Listing) {
        let mut failed = Vec::new();
        for step in &list.steps {
            self.tell();
            if let Err(error) = list.remove(step) {
                failed.push((step, error));
            }
            self.done += step.bytes + WEIGHT;
        }
        // A folder that isn't empty is only worth another try together with what is in it.
        let is_worth_it =
            |failed: &[(&Step, Error)]| failed.iter().any(|(_, error)| error.kind() != ErrorKind::DirectoryNotEmpty);
        while is_worth_it(&failed) && !self.patience.is_zero() {
            sleep(RETRY);
            self.patience = self.patience.saturating_sub(RETRY);
            self.tell();
            failed.retain_mut(|(step, error)| match list.remove(step) {
                Ok(()) => false,
                Err(again) => {
                    *error = again;
                    true
                }
            });
        }
        self.report(&list, &failed);
        self.left.extend(list.left);
    }

    fn report(&mut self, list: &Listing, failed: &[(&Step, Error)]) {
        let mut last_video = None;
        for (step, error) in failed {
            let Some(target) = list.targets.get(step.target) else { continue };
            let is_inside = |other: &Step| other.path != step.path && other.path.starts_with(&step.path);
            if step.kind == Kind::Folder && error.kind() == ErrorKind::DirectoryNotEmpty {
                let mut left = self.left.iter().chain(&list.left);
                let is_known = failed.iter().any(|(other, _)| is_inside(other))
                    || left.any(|left| matches!(&left.what, Thing::Path(path) if path.starts_with(&step.path)));
                if !is_known {
                    let why = if target.is_videos { Why::NotOurs } else { Why::Open };
                    self.left.push(Left { what: Thing::Path(step.path.clone()), bytes: 0, count: 1, why });
                }
                continue;
            }
            log::warn!("something wasn't deleted: {error}");
            let why = Why::of(error);
            // Of a video, one file that stays is enough to count.
            let video = if step.kind == Kind::Folder { Some(step.path.as_path()) } else { step.path.parent() };
            let is_counted = target.is_videos && last_video == video;
            last_video = video;
            let what = Thing::Path(target.place.clone());
            match self.left.iter_mut().find(|left| left.what == what && left.why == why) {
                Some(left) => {
                    left.bytes += step.bytes;
                    left.count += u32::from(!is_counted);
                }
                None => self.left.push(Left { what, bytes: step.bytes, count: 1, why }),
            }
        }
    }
}

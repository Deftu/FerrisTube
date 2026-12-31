use std::sync::Arc;

use anyhow::{Context, Error, Result, ensure};

use super::compute::{Compute, Program, Staging, Target};
use super::tones::Tones;
use super::{Gpu, Texture, is_removed};
use crate::colors::Colors;
use crate::watch::{CutCause, CutOut, MOST_WATCHED_AREAS, Viewer, WatchedArea};

pub const CAN_WATCH: bool = true;

const COMPARE: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/watch_compare.cso"));
const CUT: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/watch_cut.cso"));
// The same as in the shader.
const CELLS: usize = 1024;
const AGAIN: u8 = 2;
// Threads in a group of the shader that cuts, with four pixels each.
const GROUP: u32 = 64;

// An answer comes a few pictures late.
const COMPARED: usize = 6;
const CUTS: usize = 4;

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct CompareArea {
    place: [f32; 4],
    cells: [u32; 2],
    threshold: f32,
    pause: u32,
    again: u32,
    has_again: u32,
    pad: [u32; 2],
}

#[repr(C)]
struct CompareParams {
    picture: [f32; 2],
    now: u32,
    is_first: u32,
    areas: [CompareArea; MOST_WATCHED_AREAS],
}

#[repr(C)]
struct CutParams {
    place: [f32; 4],
    picture: [f32; 2],
    size: [u32; 2],
    tones: Tones,
}

// A picture that was compared.
#[derive(Clone)]
struct Moment {
    // Nobody writes into it while this holds on to it.
    picture: Arc<Texture>,
    // The part of it that is seen, in shares of the texture.
    seen: [f32; 2],
    time: f64,
    colors: Colors,
    is_first: bool,
    number: u64,
}

struct Compared {
    staging: Staging,
    // Nothing while nobody waits for it.
    moment: Option<Moment>,
    // One for each area, once they are here.
    verdicts: Option<[u8; MOST_WATCHED_AREAS]>,
}

struct Entry {
    area: usize,
    cause: CutCause,
    // In bytes.
    start: usize,
    length: usize,
}

struct Cuts {
    staging: Staging,
    entries: Vec<Entry>,
    time: f64,
    // Nothing while nobody waits for it.
    number: Option<u64>,
}

// Watches parts of the picture for one viewer, on the decoder's own device and thread, so that nothing waits for a lock.
// The decoder is a few pictures ahead of the screen, so most cut-outs are there before their picture shows.
pub struct Watcher {
    compute: Compute,
    viewer: Viewer,
    compare: Program<CompareParams>,
    cut: Program<CutParams>,
    known: Target,
    times: Target,
    answers: Target,
    pixels: Target,
    // Of `pixels`, in parts of four bytes.
    room: usize,
    compared: [Compared; COMPARED],
    cuts: [Cuts; CUTS],
    is_first: bool,
    number: u64,
    error: Option<Error>,
}

impl Watcher {
    pub fn new(gpu: &Gpu, viewer: Viewer) -> Result<Self> {
        ensure!(viewer.areas.len() <= MOST_WATCHED_AREAS, "{} areas are too many to watch", viewer.areas.len());
        let compute = Compute::new(&gpu.device, &gpu.context)?;
        let room = room_for(&viewer);
        let compared = || {
            let staging = compute.staging(MOST_WATCHED_AREAS * size_of::<u32>())?;
            anyhow::Ok(Compared { staging, moment: None, verdicts: None })
        };
        let cuts = || {
            let entries = Vec::with_capacity(MOST_WATCHED_AREAS);
            anyhow::Ok(Cuts { staging: compute.staging(room * 4)?, entries, time: 0.0, number: None })
        };
        Ok(Self {
            compare: compute.program(COMPARE).context("the shader that compares")?,
            cut: compute.program(CUT).context("the shader that cuts")?,
            known: compute.target(MOST_WATCHED_AREAS * CELLS, 4)?,
            times: compute.target(MOST_WATCHED_AREAS, 12)?,
            answers: compute.target(MOST_WATCHED_AREAS, 4)?,
            pixels: compute.target(room, 4)?,
            room,
            compared: [compared()?, compared()?, compared()?, compared()?, compared()?, compared()?],
            cuts: [cuts()?, cuts()?, cuts()?, cuts()?],
            is_first: true,
            number: 0,
            error: None,
            compute,
            viewer,
        })
    }

    pub fn viewer(&self) -> &Viewer {
        &self.viewer
    }

    // False if it needs a new one, with more room.
    pub fn change(&mut self, viewer: &Viewer) -> bool {
        let fits = viewer.areas.len() <= MOST_WATCHED_AREAS && room_for(viewer) <= self.room;
        if fits {
            self.viewer = viewer.clone();
            self.forget();
        }
        fits
    }

    // After a jump there is nothing to compare with, and nobody wants what is still on its way.
    pub fn forget(&mut self) {
        for compared in &mut self.compared {
            (compared.moment, compared.verdicts) = (None, None);
        }
        for cuts in &mut self.cuts {
            cuts.number = None;
        }
        self.is_first = true;
    }

    pub fn is_busy(&self) -> bool {
        self.compared.iter().any(|compared| compared.moment.is_some())
            || self.cuts.iter().any(|cuts| cuts.number.is_some())
    }

    pub fn is_lost(&self) -> bool {
        is_removed(self.compute.device())
    }

    // While the picture's lock is held, right after it was written. `size` is what is seen of it.
    pub(super) fn look(&mut self, picture: &Arc<Texture>, size: [u32; 2], time: f64, colors: Colors) {
        // The video goes on without it.
        if let Err(error) = self.compare(picture, size, time, colors) {
            self.error.get_or_insert(error);
        }
    }

    fn compare(&mut self, picture: &Arc<Texture>, size: [u32; 2], time: f64, colors: Colors) -> Result<()> {
        // With none free, the next picture is compared with the same cut-outs, so no change is lost.
        let Some(slot) = self.compared.iter().position(|compared| compared.moment.is_none()) else { return Ok(()) };
        let seen = [size[0] as f32 / picture.width as f32, size[1] as f32 / picture.height as f32];
        let mut areas = [CompareArea::default(); MOST_WATCHED_AREAS];
        for (to, area) in areas.iter_mut().zip(&*self.viewer.areas) {
            *to = CompareArea::new(area, seen);
        }
        let params = CompareParams {
            picture: [picture.width as f32, picture.height as f32],
            now: (time.max(0.0) * 1000.0).round() as u64 as u32,
            is_first: self.is_first.into(),
            areas,
        };
        let views = picture.views(self.compute.device())?;
        self.compute.bind(&self.compare, views, [Some(&self.known), Some(&self.answers), Some(&self.times)]);
        let ran = self.compute.run(&self.compare, &params, self.viewer.areas.len() as u32);
        self.compute.unbind();
        ran?;
        let compared = &mut self.compared[slot];
        self.compute.copy(&self.answers, &compared.staging, MOST_WATCHED_AREAS * size_of::<u32>());
        self.number += 1;
        let (picture, is_first, number) = (picture.clone(), self.is_first, self.number);
        compared.moment = Some(Moment { picture, seen, time, colors, is_first, number });
        self.is_first = false;
        Ok(())
    }

    // Takes what the graphics card has finished, and passes it on. Never waits.
    pub fn collect(&mut self) -> Result<()> {
        if let Some(error) = self.error.take() {
            return Err(error);
        }
        if self.read_verdicts()? {
            self.compute.flush();
        }
        self.read_cuts()
    }

    // Returns whether something is being cut out now.
    fn read_verdicts(&mut self) -> Result<bool> {
        let mut has_cut = false;
        // The oldest first, because a later cut-out must not come before an earlier one.
        while let Some(slot) = oldest(self.compared.iter().map(|it| it.moment.as_ref().map(|moment| moment.number))) {
            let compared = &mut self.compared[slot];
            if compared.verdicts.is_none() {
                let mut verdicts = [0; MOST_WATCHED_AREAS];
                // Nobody writes the others, which can still have a verdict from when there were more areas.
                let count = self.viewer.areas.len();
                let read = |bytes: &[u8]| {
                    for (verdict, bytes) in verdicts.iter_mut().zip(bytes.as_chunks::<4>().0).take(count) {
                        *verdict = bytes[0];
                    }
                };
                if !self.compute.read(&compared.staging, read)? {
                    break;
                }
                compared.verdicts = Some(verdicts);
            }
            let (Some(moment), Some(verdicts)) = (compared.moment.clone(), compared.verdicts) else { break };
            if verdicts.iter().any(|&verdict| verdict != 0) {
                if !self.cut_out(&moment, &verdicts)? {
                    break;
                }
                has_cut = true;
            }
            let compared = &mut self.compared[slot];
            (compared.moment, compared.verdicts) = (None, None);
        }
        Ok(has_cut)
    }

    // False if it has to be tried again, because the window is drawing the picture or every buffer is in use.
    fn cut_out(&mut self, moment: &Moment, verdicts: &[u8; MOST_WATCHED_AREAS]) -> Result<bool> {
        let Some(slot) = self.cuts.iter().position(|cuts| cuts.number.is_none()) else { return Ok(false) };
        let Some(_lock) = moment.picture.try_lock() else { return Ok(false) };
        let views = moment.picture.views(self.compute.device())?;
        let picture = [moment.picture.width as f32, moment.picture.height as f32];
        let mut tones = Tones::new(moment.colors, moment.picture.is_ten_bit);
        let cuts = &mut self.cuts[slot];
        cuts.entries.clear();
        let mut used = 0;
        let mut ran = Ok(());
        self.compute.bind(&self.cut, views, [Some(&self.pixels), None, None]);
        for (index, (area, &verdict)) in self.viewer.areas.iter().zip(verdicts).enumerate() {
            let parts = (area.size[0] * area.size[1]).div_ceil(4);
            let words = parts as usize * 3;
            if verdict == 0 || used + words > self.room {
                continue;
            }
            tones.first = used as u32;
            let params = CutParams { place: within(area.place, moment.seen), picture, size: area.size, tones };
            ran = self.compute.run(&self.cut, &params, parts.div_ceil(GROUP));
            if ran.is_err() {
                break;
            }
            let cause = match verdict {
                _ if moment.is_first => CutCause::First,
                AGAIN => CutCause::Again,
                _ => CutCause::Changed,
            };
            let length = (area.size[0] * area.size[1]) as usize * 3;
            cuts.entries.push(Entry { area: index, cause, start: used * 4, length });
            used += words;
        }
        self.compute.unbind();
        ran?;
        self.compute.copy(&self.pixels, &cuts.staging, used * 4);
        (cuts.time, cuts.number) = (moment.time, Some(moment.number));
        Ok(true)
    }

    fn read_cuts(&mut self) -> Result<()> {
        while let Some(slot) = oldest(self.cuts.iter().map(|cuts| cuts.number)) {
            let Cuts { staging, entries, time, .. } = &self.cuts[slot];
            let sink = &self.viewer.sink;
            let pass_on = |bytes: &[u8]| {
                for &Entry { area, cause, start, length } in entries {
                    if let Some(pixels) = bytes.get(start..start + length) {
                        sink.take(CutOut { area, cause, time: *time, pixels });
                    }
                }
            };
            if !self.compute.read(staging, pass_on)? {
                break;
            }
            self.cuts[slot].number = None;
        }
        Ok(())
    }
}

impl CompareArea {
    fn new(area: &WatchedArea, seen: [f32; 2]) -> Self {
        Self {
            place: within(area.place, seen),
            cells: cells_of(area.place),
            threshold: area.threshold,
            pause: area.pause.as_millis() as u32,
            again: area.again.unwrap_or_default().as_millis() as u32,
            has_again: area.again.is_some().into(),
            pad: [0; 2],
        }
    }
}

// From shares of what is seen to shares of the texture.
fn within([left, top, width, height]: [f32; 4], [across, down]: [f32; 2]) -> [f32; 4] {
    [left * across, top * down, width * across, height * down]
}

// Each about 10 by 10 pixels of a picture with 1920 by 1080, and larger once that would be too many.
fn cells_of([_, _, width, height]: [f32; 4]) -> [u32; 2] {
    let most = CELLS as f32;
    let (columns, rows) = ((width * 192.0).max(1.0), (height * 108.0).max(1.0));
    let shrink = (most / (columns * rows)).sqrt().min(1.0);
    let columns = (columns * shrink).round().clamp(1.0, most) as u32;
    [columns, ((rows * shrink).round().max(1.0) as u32).min(CELLS as u32 / columns)]
}

// For all areas at once, in parts of four bytes.
fn room_for(viewer: &Viewer) -> usize {
    let words = |area: &WatchedArea| (area.size[0] * area.size[1]).div_ceil(4) as usize * 3;
    viewer.areas.iter().map(words).sum::<usize>().max(1)
}

fn oldest(numbers: impl Iterator<Item = Option<u64>>) -> Option<usize> {
    let waiting = numbers.enumerate().filter_map(|(slot, number)| Some((number?, slot)));
    waiting.min().map(|(_, slot)| slot)
}

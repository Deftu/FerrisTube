use std::sync::Arc;

use serde_json::Value;

use crate::own_host::own_address;

const MAX_LEVELS: usize = 8;
const MAX_SHEETS: usize = 2000;
const MAX_SIDE: u32 = 4096;

// Small pictures of the whole video, many to an image, for seeking.
#[derive(Clone, Debug)]
pub struct Storyboard {
    // From small to large.
    levels: Vec<StoryboardLevel>,
}

// The pictures in one size.
#[derive(Clone, Debug)]
pub struct StoryboardLevel {
    pub width: u32,
    pub height: u32,
    pub tiles: u32,
    pub columns: u32,
    pub rows: u32,
    // Seconds.
    pub interval: f64,
    // Addresses, or files on this computer.
    pub sheets: Vec<Arc<str>>,
}

// Where one picture is, in pixels of its sheet. The last sheet can be smaller than the others.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StoryboardTile<'a> {
    pub sheet: &'a Arc<str>,
    pub sheet_width: u32,
    pub sheet_height: u32,
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
}

impl Storyboard {
    pub(crate) fn read(storyboards: &Value, duration: f64) -> Option<Self> {
        let mut parts = storyboards["playerStoryboardSpecRenderer"]["spec"].as_str()?.split('|');
        let address = parts.next()?;
        let mut levels: Vec<_> = parts
            .take(MAX_LEVELS)
            .enumerate()
            .filter_map(|(index, level)| Some((level, StoryboardLevel::read(address, index, level, duration)?)))
            .collect();
        // The first level only has 100 pictures however long the video is.
        if levels.len() > 1 && levels[0].0.contains("#default#") {
            levels.remove(0);
        }
        let mut levels: Vec<_> = levels.into_iter().map(|(_, level)| level).collect();
        levels.sort_by_key(|level| level.width);
        (!levels.is_empty()).then_some(Self { levels })
    }

    // For a video on this computer. Nothing if its numbers don't fit together.
    pub fn saved(level: StoryboardLevel) -> Option<Self> {
        level.is_sound().then(|| Self { levels: vec![level] })
    }

    // The largest one with no more sheets than this.
    pub fn largest(&self, max_sheets: usize) -> Option<&StoryboardLevel> {
        self.levels.iter().rev().find(|level| level.sheets.len() <= max_sheets)
    }

    // `width` is how wide the picture will be drawn, in pixels of the screen.
    pub fn tile(&self, time: f64, width: u32) -> Option<StoryboardTile<'_>> {
        self.level(width)?.tile(time)
    }

    // The seconds between two pictures.
    pub fn interval(&self, width: u32) -> Option<f64> {
        self.level(width).map(|level| level.interval)
    }

    // The sheets after and before the one that `tile` returns.
    pub fn neighbours(&self, time: f64, width: u32) -> [Option<&Arc<str>>; 2] {
        let sheet = || {
            let level = self.level(width)?;
            let sheet = level.tile(time)?.sheet;
            Some((level, level.sheets.iter().position(|known| Arc::ptr_eq(known, sheet))?))
        };
        let Some((level, index)) = sheet() else { return [None; 2] };
        [level.sheets.get(index + 1), index.checked_sub(1).and_then(|before| level.sheets.get(before))]
    }

    fn level(&self, width: u32) -> Option<&StoryboardLevel> {
        self.levels.iter().find(|level| level.width >= width).or_else(|| self.levels.last())
    }
}

impl StoryboardLevel {
    fn is_sound(&self) -> bool {
        let sizes = [self.width, self.height, self.columns, self.rows];
        sizes.iter().all(|size| (1..=MAX_SIDE).contains(size))
            && self.tiles > 0
            && self.interval > 0.0
            && self.interval.is_finite()
            && self.sheets.len() <= MAX_SHEETS
            && usize::try_from(self.tiles.div_ceil(self.columns * self.rows)) == Ok(self.sheets.len())
    }

    // Reads "80#45#62#10#10#5000#M$M#rs$AOn4C": the size of a picture, how many there are, the columns and
    // rows of a sheet, the time between two pictures, the sheet's name and the signature.
    fn read(address: &str, index: usize, level: &str, duration: f64) -> Option<Self> {
        let mut fields = level.split('#');
        let mut size = |max: u32| fields.next()?.parse::<u32>().ok().filter(|size| (1..=max).contains(size));
        let (width, height, tiles) = (size(MAX_SIDE)?, size(MAX_SIDE)?, size(u32::MAX)?);
        let (columns, rows) = (size(MAX_SIDE)?, size(MAX_SIDE)?);
        let interval = f64::from(fields.next()?.parse::<u32>().ok()?) / 1000.0;
        let interval = if interval > 0.0 { interval } else { duration / f64::from(tiles) };
        let (name, signature) = (fields.next()?, fields.next()?);
        let count = tiles.div_ceil(columns.checked_mul(rows)?);
        if usize::try_from(count).ok()? > MAX_SHEETS {
            return None;
        }
        let address = address.replace("$N", name).replace("$L", &index.to_string());
        let sheets = (0..count).map(|sheet| {
            let mut url = own_address(&address.replace("$M", &sheet.to_string()))?;
            url.query_pairs_mut().append_pair("sigh", signature);
            Some(String::from(url).into())
        });
        let level = Self { width, height, tiles, columns, rows, interval, sheets: sheets.collect::<Option<_>>()? };
        level.is_sound().then_some(level)
    }

    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "a cast from a float stops at the ends"
    )]
    fn tile(&self, time: f64) -> Option<StoryboardTile<'_>> {
        let tile = ((time / self.interval).round() as u32).min(self.tiles - 1);
        let on_sheet = self.columns * self.rows;
        let (sheet, tile) = (tile / on_sheet, tile % on_sheet);
        let used = (self.tiles - sheet * on_sheet).min(on_sheet);
        Some(StoryboardTile {
            sheet: self.sheets.get(sheet as usize)?,
            sheet_width: used.min(self.columns) * self.width,
            sheet_height: used.div_ceil(self.columns) * self.height,
            x: tile % self.columns * self.width,
            y: tile / self.columns * self.height,
            width: self.width,
            height: self.height,
        })
    }
}

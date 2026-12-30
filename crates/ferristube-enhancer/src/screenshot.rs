use std::fs::{OpenOptions, create_dir_all, remove_file};
use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail, ensure};
use png::{BitDepth, ColorType, Compression, Encoder, SrgbRenderingIntent};

use crate::hdr::{Light, Tone};

const MAX_TITLE: usize = 100;
const MAX_COPIES: u32 = 1000;
const RESERVED: &str = "<>:\"/\\|?*";

// One picture of a video, as it was decoded: a plane of luma, then one of chroma with half the size.
pub struct Still {
    pub width: u32,
    pub height: u32,
    pub samples: Vec<u8>,
    // Each sample takes two bytes, and the upper 10 bits count.
    pub is_ten_bit: bool,
    // How much red and blue count in the luma.
    pub luma: (f32, f32),
    pub is_full_range: bool,
    pub light: Light,
}

// The picture as a PNG, and a small one to look at.
pub struct Developed {
    pub png: Vec<u8>,
    pub small: Vec<u8>,
}

impl Still {
    // The small one is as wide as `small_width`, or as the picture if that is narrower.
    pub fn develop(&self, small_width: u32) -> Result<Developed> {
        let rgb = self.rgb()?;
        let (width, height, small) = shrink(&rgb, (self.width, self.height), small_width);
        Ok(Developed { png: encode(&rgb, self.width, self.height)?, small: encode(&small, width, height)? })
    }

    // Another picture out of this one. For each of its pixels, `places` has where that is here, from 0 to 1. It's black
    // where there is nothing. Its sides have to be even.
    pub fn rearranged(&self, width: u32, height: u32, places: &[Option<[f32; 2]>]) -> Result<Self> {
        let (across, down) = (width as usize, height as usize);
        ensure!(across % 2 == 0 && down % 2 == 0 && places.len() == across * down, "a view of {width}x{height}");
        let size = if self.is_ten_bit { 2 } else { 1 };
        let (own_width, own_height) = (self.width as usize, self.height as usize);
        ensure!(self.samples.len() == own_width * own_height * 3 / 2 * size, "the picture is incomplete");
        let (luma, chroma) = self.samples.split_at(own_width * own_height * size);
        let read = |plane: &[u8], index: usize| match self.is_ten_bit {
            true => f32::from(u16::from_le_bytes([plane[2 * index], plane[2 * index + 1]])),
            false => f32::from(plane[index]),
        };
        // Between the four samples around a place, in a plane with `step` values for each of them.
        let mix = |plane: &[u8], [x, y]: [f32; 2], columns: usize, rows: usize, step: usize, part: usize| {
            let (x, y) = (x.clamp(0.0, columns as f32 - 1.0), y.clamp(0.0, rows as f32 - 1.0));
            let (left, top) = (x as usize, y as usize);
            let (right, bottom) = ((left + 1).min(columns - 1), (top + 1).min(rows - 1));
            let at = |x: usize, y: usize| read(plane, (y * columns + x) * step + part);
            let (x, y) = (x.fract(), y.fract());
            let upper = at(left, top) * (1.0 - x) + at(right, top) * x;
            let lower = at(left, bottom) * (1.0 - x) + at(right, bottom) * x;
            upper * (1.0 - y) + lower * y
        };
        let mut samples = Vec::with_capacity(across * down * 3 / 2 * size);
        let mut write = |value: f32| match self.is_ten_bit {
            true => samples.extend((value.round() as u16).to_le_bytes()),
            false => samples.push(value.round() as u8),
        };
        let unit = if self.is_ten_bit { 256.0 } else { 1.0 };
        let (black, grey) = (if self.is_full_range { 0.0 } else { 16.0 * unit }, 128.0 * unit);
        let place = |[x, y]: [f32; 2]| [x * self.width as f32 - 0.5, y * self.height as f32 - 0.5];
        for at in places {
            let at = at.map(place);
            write(at.map_or(black, |at| mix(luma, at, own_width, own_height, 1, 0)));
        }
        for row in places.chunks_exact(2 * across) {
            for column in (0..across).step_by(2) {
                // Each sample is on the left one of two columns, and between two rows.
                let around = [row[column], row[across + column]].map(|at| at.map(place));
                for part in 0..2 {
                    let values = around
                        .into_iter()
                        .flatten()
                        .map(|[x, y]| mix(chroma, [x / 2.0, (y - 0.5) / 2.0], own_width / 2, own_height / 2, 2, part));
                    let (sum, count) = values.fold((0.0, 0.0), |(sum, count), value| (sum + value, count + 1.0));
                    write(if count > 0.0 { sum / count } else { grey });
                }
            }
        }
        Ok(Self { width, height, samples, light: self.light, ..*self })
    }

    fn rgb(&self) -> Result<Vec<u8>> {
        let (width, height) = (self.width as usize, self.height as usize);
        ensure!(width >= 2 && height >= 2 && width % 2 == 0 && height % 2 == 0, "a picture of {width}x{height}");
        let size = if self.is_ten_bit { 2 } else { 1 };
        ensure!(self.samples.len() == width * height * 3 / 2 * size, "the picture is incomplete");
        let (luma, chroma) = self.samples.split_at(width * height * size);
        let tone = Tone::new(self.light);
        let mut rgb = Vec::with_capacity(width * height * 3);
        let mut write = |color: [f32; 3]| {
            let color = tone.as_ref().map_or(color, |tone| tone.fit(color.map(|part| part / 255.0)));
            rgb.extend(color.map(|part| part.round().clamp(0.0, 255.0) as u8));
        };
        if self.is_ten_bit {
            let sample = |bytes: &[u8; 2]| f32::from(u16::from_le_bytes(*bytes) >> 6);
            self.convert(luma.as_chunks().0, chroma.as_chunks().0, sample, &mut write);
        } else {
            self.convert(luma, chroma, |&byte| f32::from(byte), &mut write);
        }
        Ok(rgb)
    }

    // Gives each colour from 0 to 255, or what is over and under that.
    fn convert<T>(&self, luma: &[T], chroma: &[T], sample: impl Fn(&T) -> f32, write: &mut impl FnMut([f32; 3])) {
        let (width, height) = (self.width as usize, self.height as usize);
        let (kr, kb) = self.luma;
        let kg = 1.0 - kr - kb;
        // Of 10 bits, the range that is left out is four times as large, and all of it isn't quite.
        let (unit, whole) = if self.is_ten_bit { (4.0, 1023.0) } else { (1.0, 255.0) };
        let (black, luma_scale, chroma_scale) = if self.is_full_range {
            (0.0, 255.0 / whole, 255.0 / whole)
        } else {
            (16.0 * unit, 255.0 / (219.0 * unit), 255.0 / (224.0 * unit))
        };
        let red = 2.0 * (1.0 - kr) * chroma_scale;
        let blue = 2.0 * (1.0 - kb) * chroma_scale;
        let (green_blue, green_red) = (blue * kb / kg, red * kr / kg);

        let mut chroma_row = vec![(0.0_f32, 0.0_f32); width / 2];
        for (y, row) in luma.chunks_exact(width).enumerate() {
            // Each sample lies between two rows, and on the left one of two columns.
            let near = y / 2;
            let far = if y % 2 == 0 { near.saturating_sub(1) } else { (near + 1).min(height / 2 - 1) };
            let rows = [&chroma[near * width..][..width], &chroma[far * width..][..width]];
            let [(near, _), (far, _)] = rows.map(<[T]>::as_chunks::<2>);
            for (mixed, (near, far)) in chroma_row.iter_mut().zip(near.iter().zip(far)) {
                let mix = |part: usize| 0.75 * sample(&near[part]) + 0.25 * sample(&far[part]) - 128.0 * unit;
                *mixed = (mix(0), mix(1));
            }
            for (x, luma) in row.iter().enumerate() {
                let here = chroma_row[x / 2];
                let (cb, cr) = if x % 2 == 0 {
                    here
                } else {
                    let next = chroma_row[(x / 2 + 1).min(width / 2 - 1)];
                    ((here.0 + next.0) / 2.0, (here.1 + next.1) / 2.0)
                };
                let luma = (sample(luma) - black) * luma_scale;
                write([luma + red * cr, luma - green_blue * cb - green_red * cr, luma + blue * cb]);
            }
        }
    }
}

fn encode(rgb: &[u8], width: u32, height: u32) -> Result<Vec<u8>> {
    let mut png = Vec::new();
    let mut encoder = Encoder::new(&mut png, width, height);
    encoder.set_color(ColorType::Rgb);
    encoder.set_depth(BitDepth::Eight);
    encoder.set_compression(Compression::Fast);
    encoder.set_source_srgb(SrgbRenderingIntent::Perceptual);
    let mut writer = encoder.write_header()?;
    writer.write_image_data(rgb)?;
    writer.finish()?;
    Ok(png)
}

// Each new pixel is the average of the ones it stands for.
fn shrink(rgb: &[u8], (width, height): (u32, u32), wanted: u32) -> (u32, u32, Vec<u8>) {
    let new_width = wanted.clamp(1, width);
    let new_height = (height * new_width / width).max(1);
    let span = |at: u32, new: u32, old: u32| {
        let start = at * old / new;
        (start as usize, ((at + 1) * old / new).max(start + 1) as usize)
    };
    let mut small = Vec::with_capacity(new_width as usize * new_height as usize * 3);
    for y in 0..new_height {
        let (top, bottom) = span(y, new_height, height);
        for x in 0..new_width {
            let (left, right) = span(x, new_width, width);
            let mut sum = [0_u32; 3];
            for row in top..bottom {
                let start = (row * width as usize + left) * 3;
                for pixel in rgb[start..][..(right - left) * 3].as_chunks::<3>().0 {
                    sum.iter_mut().zip(pixel).for_each(|(sum, part)| *sum += u32::from(*part));
                }
            }
            let count = ((bottom - top) * (right - left)) as u32;
            small.extend(sum.map(|sum| (sum / count) as u8));
        }
    }
    (new_width, new_height, small)
}

// Reads like "Title 1.02.03.png".
pub fn file_name(title: &str, position: f64) -> String {
    let is_allowed = |c: &char| !c.is_control() && !RESERVED.contains(*c);
    let title: String = title.chars().filter(is_allowed).take(MAX_TITLE).collect();
    // Windows drops a dot or a space at the end, and keeps some words for itself.
    let title = title.split_whitespace().collect::<Vec<_>>().join(" ");
    let title = title.trim_matches(['.', ' ']);
    let title = if title.is_empty() { "Video" } else { title };
    let seconds = position.max(0.0) as u64;
    let (hours, minutes, seconds) = (seconds / 3600, seconds / 60 % 60, seconds % 60);
    if hours > 0 {
        format!("{title} {hours}.{minutes:02}.{seconds:02}")
    } else {
        format!("{title} {minutes}.{seconds:02}")
    }
}

// Never writes over a file that is there.
pub fn save(png: &[u8], folder: &Path, name: &str) -> Result<PathBuf> {
    create_dir_all(folder).with_context(|| format!("making {}", folder.display()))?;
    for copy in 1..=MAX_COPIES {
        let name = if copy == 1 { format!("{name}.png") } else { format!("{name} ({copy}).png") };
        let path = folder.join(name);
        match OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(mut file) => {
                let written = file.write_all(png).with_context(|| format!("writing {}", path.display()));
                if written.is_err() {
                    drop(file);
                    let _ = remove_file(&path);
                }
                return written.map(|()| path);
            }
            Err(error) if error.kind() == ErrorKind::AlreadyExists => {}
            Err(error) => return Err(error).with_context(|| format!("making {}", path.display())),
        }
    }
    bail!("there are {MAX_COPIES} pictures of this moment")
}

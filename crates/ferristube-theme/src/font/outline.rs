use skrifa::GlyphId;
use skrifa::outline::{DrawSettings, OutlineGlyphCollection, OutlinePen};
use skrifa::prelude::{LocationRef, Size};
use skrifa::raw::tables::glyf::CurvePoint;
use write_fonts::tables::glyf::{Contour, SimpleGlyph};

use crate::font::FontFault;
use crate::limits::GLYPH_POINTS;

// How far a letter may reach, in heights of a letter.
const ASIDE: (f32, f32) = (-2.0, 3.0);
const UP: (f32, f32) = (-1.5, 2.5);

#[derive(Clone, Copy)]
struct Point {
    x: f32,
    y: f32,
    is_on_line: bool,
}

// Draws one glyph into points of our own. Parts that it takes from other glyphs become its own, and programs in it are
// left behind. None if there's nothing to see.
pub fn outline(glyphs: &OutlineGlyphCollection, glyph: GlyphId, units: u16) -> Result<Option<SimpleGlyph>, FontFault> {
    let glyph = glyphs.get(glyph).ok_or(FontFault::Damaged)?;
    let mut pen = Pen::default();
    let settings = DrawSettings::unhinted(Size::unscaled(), LocationRef::default());
    glyph.draw(settings, &mut pen).map_err(|_| FontFault::Damaged)?;
    pen.end();
    if pen.count > GLYPH_POINTS {
        return Err(FontFault::TooDetailed);
    }
    let units = f32::from(units);
    let is_within = |value: f32, (least, most): (f32, f32)| (least * units..=most * units).contains(&value);
    let mut points = pen.contours.iter().flatten();
    if !points.all(|point| is_within(point.x, ASIDE) && is_within(point.y, UP)) {
        return Err(FontFault::Reach);
    }
    if pen.contours.is_empty() {
        return Ok(None);
    }
    let contours = pen.contours.into_iter().map(|contour| {
        let points = contour.into_iter().map(|point| CurvePoint {
            x: point.x.round() as i16,
            y: point.y.round() as i16,
            on_curve: point.is_on_line,
            cubic: false,
        });
        Contour::from(points.collect::<Vec<_>>())
    });
    let mut glyph = SimpleGlyph { contours: contours.collect(), ..SimpleGlyph::default() };
    glyph.recompute_bounding_box();
    Ok(Some(glyph))
}

#[derive(Default)]
struct Pen {
    contours: Vec<Vec<Point>>,
    open: Vec<Point>,
    count: usize,
}

impl Pen {
    fn add(&mut self, x: f32, y: f32, is_on_line: bool) {
        self.count += 1;
        // The rest only has to be counted.
        if self.count <= GLYPH_POINTS {
            self.open.push(Point { x, y, is_on_line });
        }
    }

    fn end(&mut self) {
        let mut points = std::mem::take(&mut self.open);
        if let (Some(first), Some(last)) = (points.first(), points.last())
            && points.len() > 1
            && first.is_on_line
            && last.is_on_line
            && (first.x, first.y) == (last.x, last.y)
        {
            points.pop();
        }
        let points = without_middles(&points);
        // Fewer have no inside.
        if points.len() > 2 {
            self.contours.push(points);
        }
    }
}

// A point right between two that bend the line goes without saying in this format. Dropping it also keeps it from being
// rounded to another place.
fn without_middles(points: &[Point]) -> Vec<Point> {
    let beside = |index: usize| {
        let before = index.checked_sub(1).unwrap_or(points.len() - 1);
        Some((points.get(before)?, points.get(index + 1).or(points.first())?))
    };
    let is_middle = |index: usize, point: &Point| {
        beside(index).is_some_and(|(before, after)| {
            point.is_on_line
                && !before.is_on_line
                && !after.is_on_line
                && point.x == (before.x + after.x) / 2.0
                && point.y == (before.y + after.y) / 2.0
        })
    };
    points.iter().enumerate().filter(|(index, point)| !is_middle(*index, point)).map(|(_, point)| *point).collect()
}

impl OutlinePen for Pen {
    fn move_to(&mut self, x: f32, y: f32) {
        self.end();
        self.add(x, y, true);
    }

    fn line_to(&mut self, x: f32, y: f32) {
        self.add(x, y, true);
    }

    fn quad_to(&mut self, control_x: f32, control_y: f32, x: f32, y: f32) {
        self.add(control_x, control_y, false);
        self.add(x, y, true);
    }

    // Only other kinds of fonts have these, and they were refused before.
    fn curve_to(&mut self, _: f32, _: f32, _: f32, _: f32, x: f32, y: f32) {
        self.add(x, y, true);
    }

    fn close(&mut self) {
        self.end();
    }
}

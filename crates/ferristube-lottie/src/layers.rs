use anyhow::{Context, Result, ensure};
use tiny_skia::{
    BlendMode, FillRule, Mask as Cover, MaskType, Paint, PathBuilder, Pixmap, PixmapPaint, Point, Rect, Transform,
};

use crate::limits::{Budget, NESTING, shows};
use crate::outline::Outline;
use crate::shapes::{Drawing, Item};
use crate::value::{Motion, Numbers, Track};

#[derive(Debug)]
pub struct Layer {
    pub content: Content,
    pub motion: Motion,
    // Another layer that it moves along with, as its place among them. So are `matte` and those in it.
    pub parent: Option<usize>,
    pub span: [f32; 2],
    pub is_hidden: bool,
    // It only says where another layer shows.
    pub is_matte: bool,
    pub matte: Option<Matte>,
    pub masks: Vec<Mask>,
    pub blend: BlendMode,
}

#[derive(Debug)]
pub enum Content {
    Nothing,
    Plain { size: [f32; 2], color: [u8; 3] },
    Shapes(Vec<Item>),
    Layers { comp: usize, size: [f32; 2], start: f32, stretch: f32, remap: Option<Track<Numbers>> },
}

#[derive(Debug)]
pub struct Matte {
    pub layer: usize,
    pub kind: MaskType,
    pub is_inverted: bool,
}

#[derive(Debug)]
pub struct Mask {
    pub line: Track<Outline>,
    pub opacity: Track<Numbers>,
    pub mode: MaskMode,
    pub is_inverted: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MaskMode {
    Add,
    Subtract,
    Intersect,
}

// Draws one picture.
pub struct Painter<'a> {
    pub comps: &'a [Vec<Layer>],
    pub rate: f32,
    pub budget: Budget,
}

impl Painter<'_> {
    pub fn layers(
        &mut self,
        layers: &[Layer],
        time: f32,
        (base, opacity): (Transform, f32),
        picture: &mut Pixmap,
        depth: usize,
    ) -> Result<()> {
        // The first one is on top.
        for layer in layers.iter().rev().filter(|layer| !layer.is_matte && !layer.is_hidden) {
            self.layer(layers, layer, time, (base, opacity), picture, depth)?;
        }
        Ok(())
    }

    fn layer(
        &mut self,
        layers: &[Layer],
        layer: &Layer,
        time: f32,
        (base, opacity): (Transform, f32),
        picture: &mut Pixmap,
        depth: usize,
    ) -> Result<()> {
        ensure!(depth < NESTING, "its layers are too deep in each other");
        self.budget.layer()?;
        let [from, until] = layer.span;
        let opacity = opacity * layer.motion.opacity(time);
        if time < from || time >= until || opacity <= 0.0 {
            return Ok(());
        }
        let mut matrix = layer.motion.matrix(time);
        let mut parent = layer.parent;
        while let Some(above) = parent.and_then(|index| layers.get(index)) {
            self.budget.items(1)?;
            matrix = above.motion.matrix(time).pre_concat(matrix);
            parent = above.parent;
        }
        let matrix = base.pre_concat(matrix);
        let drawing = match &layer.content {
            Content::Shapes(items) => Some(Drawing::new(items, time, &mut self.budget)?),
            _ => None,
        };
        // Nothing of other layers shows beyond the edges of a comp.
        let frame = match &layer.content {
            Content::Layers { size, .. } if !covers(*size, matrix, picture) => Some(*size),
            _ => None,
        };
        let has_parts = match &drawing {
            Some(drawing) => drawing.overlaps(),
            None => matches!(layer.content, Content::Layers { .. }),
        };
        let is_simple = layer.matte.is_none() && layer.masks.is_empty() && layer.blend == BlendMode::SourceOver;
        if is_simple && frame.is_none() && (opacity >= 1.0 || !has_parts) {
            return self.content(layer, drawing.as_ref(), time, (matrix, opacity), picture, depth);
        }
        let mut surface = self.surface(picture)?;
        self.content(layer, drawing.as_ref(), time, (matrix, 1.0), &mut surface, depth)?;
        if let Some([width, height]) = frame {
            let mut cover = Cover::new(picture.width(), picture.height()).expect("a picture has a size");
            let rect = Rect::from_xywh(0.0, 0.0, width, height).context("a layer has no size")?;
            if shows(rect, 0.0, matrix)? {
                cover.fill_path(&PathBuilder::from_rect(rect), FillRule::Winding, true, matrix);
            }
            surface.apply_mask(&cover);
        }
        if !layer.masks.is_empty() {
            surface.apply_mask(&self.masks(&layer.masks, time, matrix, picture)?);
        }
        if let Some(matte) = &layer.matte {
            let mut shown = self.surface(picture)?;
            if let Some(above) = layers.get(matte.layer) {
                self.layer(layers, above, time, (base, 1.0), &mut shown, depth + 1)?;
            }
            let mut cover = Cover::from_pixmap(shown.as_ref(), matte.kind);
            if matte.is_inverted {
                cover.invert();
            }
            surface.apply_mask(&cover);
        }
        let paint = PixmapPaint { opacity, blend_mode: layer.blend, ..PixmapPaint::default() };
        picture.draw_pixmap(0, 0, surface.as_ref(), &paint, Transform::identity(), None);
        Ok(())
    }

    fn surface(&mut self, picture: &Pixmap) -> Result<Pixmap> {
        self.budget.surface()?;
        Ok(Pixmap::new(picture.width(), picture.height()).expect("a picture has a size"))
    }

    fn content(
        &mut self,
        layer: &Layer,
        drawing: Option<&Drawing>,
        time: f32,
        (matrix, opacity): (Transform, f32),
        picture: &mut Pixmap,
        depth: usize,
    ) -> Result<()> {
        match &layer.content {
            Content::Nothing => Ok(()),
            Content::Shapes(_) => match drawing {
                Some(drawing) => drawing.paint(matrix, opacity, picture, &mut self.budget),
                None => Ok(()),
            },
            Content::Plain { size: [width, height], color: [red, green, blue] } => {
                let rect = Rect::from_xywh(0.0, 0.0, *width, *height).context("a layer has no size")?;
                if shows(rect, 0.0, matrix)? {
                    let mut paint = Paint::default();
                    paint.set_color_rgba8(*red, *green, *blue, (opacity * 255.0).round() as u8);
                    picture.fill_rect(rect, &paint, matrix, None);
                }
                Ok(())
            }
            Content::Layers { comp, start, stretch, remap, .. } => {
                let inside = match remap {
                    Some(remap) => remap.number(time) * self.rate,
                    None => (time - start) / stretch,
                };
                let comps = self.comps;
                let Some(layers) = comps.get(*comp) else { return Ok(()) };
                self.layers(layers, inside, (matrix, opacity), picture, depth + 1)
            }
        }
    }

    fn masks(&mut self, masks: &[Mask], time: f32, matrix: Transform, picture: &Pixmap) -> Result<Cover> {
        let new = || Cover::new(picture.width(), picture.height()).expect("a picture has a size");
        let mut all = new();
        if masks.first().is_some_and(|mask| mask.mode != MaskMode::Add) {
            all.invert();
        }
        for mask in masks {
            self.budget.surface()?;
            let (mut cover, mut path) = (new(), PathBuilder::new());
            let line = mask.line.at(time);
            self.budget.points(line.knots.len())?;
            Outline { is_closed: true, ..line }.draw(Transform::identity(), &mut path);
            if let Some(path) = path.finish()
                && shows(path.bounds(), 0.0, matrix)?
            {
                cover.fill_path(&path, FillRule::Winding, true, matrix);
            }
            if mask.is_inverted {
                cover.invert();
            }
            let opacity = (mask.opacity.share(time).clamp(0.0, 1.0) * 255.0).round() as u8;
            for (all, one) in all.data_mut().iter_mut().zip(cover.data()) {
                let one = times(*one, opacity);
                *all = match mask.mode {
                    MaskMode::Add => 255 - times(255 - *all, 255 - one),
                    MaskMode::Subtract => times(*all, 255 - one),
                    MaskMode::Intersect => times(*all, one),
                };
            }
        }
        Ok(all)
    }
}

// Of shares from 0 to 255.
fn times(one: u8, other: u8) -> u8 {
    ((u16::from(one) * u16::from(other) + 127) / 255) as u8
}

fn covers([width, height]: [f32; 2], matrix: Transform, picture: &Pixmap) -> bool {
    let Some(back) = matrix.invert() else { return false };
    let (right, bottom) = (picture.width() as f32, picture.height() as f32);
    [(0.0, 0.0), (right, 0.0), (0.0, bottom), (right, bottom)].into_iter().all(|(x, y)| {
        let mut point = Point::from_xy(x, y);
        back.map_point(&mut point);
        // Less than what a pixel shows.
        let edge = 0.05;
        point.x >= -edge && point.y >= -edge && point.x <= width + edge && point.y <= height + edge
    })
}

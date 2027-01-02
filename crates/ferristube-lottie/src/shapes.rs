use anyhow::Result;
use tiny_skia::{
    Color, FillRule, GradientStop, LineCap, LineJoin, LinearGradient, Paint, PathBuilder, Pixmap, Point,
    RadialGradient, Shader, SpreadMode, Stroke, StrokeDash, Transform,
};

use crate::limits::{Budget, COPIES, CORNERS, DASHES, shows};
use crate::outline::{Outline, Star};
use crate::value::{Motion, Numbers, Place, Track};

#[derive(Debug)]
pub enum Item {
    Group { items: Vec<Item>, motion: Motion },
    Line { line: Track<Outline>, is_backwards: bool },
    Rect { place: Place, size: Track<Numbers>, radius: Track<Numbers>, is_backwards: bool },
    Oval { place: Place, size: Track<Numbers>, is_backwards: bool },
    Star(Box<StarItem>),
    Fill { color: Brush, opacity: Track<Numbers>, rule: FillRule },
    Stroke(Box<StrokeItem>),
    Trim(Box<Trim>),
    Round(Track<Numbers>),
    Repeat(Box<Repeat>),
}

#[derive(Debug)]
pub struct StarItem {
    pub place: Place,
    pub corners: Track<Numbers>,
    pub turn: Track<Numbers>,
    pub radius: Track<Numbers>,
    pub roundness: Track<Numbers>,
    pub inner: Option<[Track<Numbers>; 2]>,
    pub is_backwards: bool,
}

#[derive(Debug)]
pub struct StrokeItem {
    pub color: Brush,
    pub opacity: Track<Numbers>,
    pub width: Track<Numbers>,
    pub cap: LineCap,
    pub join: LineJoin,
    pub miter: f32,
    pub dashes: Vec<Track<Numbers>>,
    pub dash_offset: Track<Numbers>,
}

#[derive(Debug)]
pub struct Trim {
    pub start: Track<Numbers>,
    pub end: Track<Numbers>,
    // In degrees.
    pub offset: Track<Numbers>,
    // All outlines count as one long one.
    pub is_joined: bool,
}

#[derive(Debug)]
pub struct Repeat {
    pub copies: Track<Numbers>,
    pub offset: Track<Numbers>,
    pub motion: Motion,
    pub opacity: [Track<Numbers>; 2],
    pub is_last_above: bool,
}

#[derive(Debug)]
pub enum Brush {
    Plain(Track<Numbers>),
    Gradient { is_round: bool, start: Track<Numbers>, end: Track<Numbers>, colors: usize, stops: Track<Vec<f32>> },
}

impl Brush {
    fn shader(&self, time: f32, opacity: f32) -> Option<Shader<'static>> {
        let solid = |red: f32, green: f32, blue: f32, alpha: f32| {
            let [red, green, blue, alpha] = [red, green, blue, alpha * opacity].map(|part| part.clamp(0.0, 1.0));
            Color::from_rgba(red, green, blue, alpha)
        };
        let (is_round, start, end, colors, stops) = match self {
            Self::Plain(track) => {
                let [red, green, blue, _] = track.at(time);
                return solid(red, green, blue, 1.0).map(Shader::SolidColor);
            }
            Self::Gradient { is_round, start, end, colors, stops } => (*is_round, start, end, *colors, stops),
        };
        let all = stops.at(time);
        let (colors, clear) = all.split_at_checked(colors * 4)?;
        let (colors, clear) = (colors.as_chunks::<4>().0, clear.as_chunks::<2>().0);
        let mut places: Vec<_> = colors.iter().map(|stop| stop[0]).chain(clear.iter().map(|stop| stop[0])).collect();
        places.sort_by(f32::total_cmp);
        places.dedup();
        let stops = places.into_iter().filter_map(|place| {
            let [red, green, blue] =
                between_stops(colors, place).map_or([0.0; 3], |[_, red, green, blue]| [red, green, blue]);
            let alpha = between_stops(clear, place).map_or(1.0, |[_, alpha]| alpha);
            Some(GradientStop::new(place.clamp(0.0, 1.0), solid(red, green, blue, alpha)?))
        });
        let (stops, [x, y], [end_x, end_y]) = (stops.collect(), start.pair(time), end.pair(time));
        let (start, end) = (Point::from_xy(x, y), Point::from_xy(end_x, end_y));
        if is_round {
            let radius = (end_x - x).hypot(end_y - y);
            RadialGradient::new(start, 0.0, start, radius, stops, SpreadMode::Pad, Transform::identity())
        } else {
            LinearGradient::new(start, end, stops, SpreadMode::Pad, Transform::identity())
        }
    }
}

// What a gradient has at this place. The first number of a stop is its own place.
fn between_stops<const N: usize>(stops: &[[f32; N]], place: f32) -> Option<[f32; N]> {
    let after = stops.partition_point(|stop| stop[0] < place);
    let (Some(from), Some(to)) = (after.checked_sub(1).and_then(|index| stops.get(index)), stops.get(after)) else {
        return stops.get(after).or(stops.last()).copied();
    };
    let way = to[0] - from[0];
    let share = if way > 0.0 { (place - from[0]) / way } else { 1.0 };
    Some(std::array::from_fn(|index| from[index] + (to[index] - from[index]) * share))
}

// Outlines with their way to the group that is being read.
#[derive(Clone)]
struct Shape {
    outlines: Vec<Outline>,
    matrix: Transform,
}

// A fill or a stroke. What is above it in the file can still change its shapes.
#[derive(Clone)]
struct Draw<'a> {
    item: &'a Item,
    // With where each was when it was filled.
    shapes: Vec<(usize, Transform)>,
    matrix: Transform,
    opacity: f32,
}

// Everything that a layer draws at one time. The first one is on top.
pub struct Drawing<'a> {
    time: f32,
    shapes: Vec<Shape>,
    draws: Vec<Draw<'a>>,
}

impl<'a> Drawing<'a> {
    pub fn new(items: &'a [Item], time: f32, budget: &mut Budget) -> Result<Self> {
        let mut drawing = Self { time, shapes: Vec::new(), draws: Vec::new() };
        drawing.walk(items, budget)?;
        Ok(drawing)
    }

    // Whether something shows through something else once it's see-through.
    pub fn overlaps(&self) -> bool {
        self.draws.len() > 1
    }

    fn walk(&mut self, items: &'a [Item], budget: &mut Budget) -> Result<()> {
        let (time, first, first_draw) = (self.time, self.shapes.len(), self.draws.len());
        for item in items {
            budget.items(1)?;
            match item {
                Item::Group { items, motion } => {
                    let (shape, draw) = (self.shapes.len(), self.draws.len());
                    self.walk(items, budget)?;
                    let (matrix, opacity) = (motion.matrix(time), motion.opacity(time));
                    for shape in &mut self.shapes[shape..] {
                        shape.matrix = matrix.pre_concat(shape.matrix);
                    }
                    for draw in &mut self.draws[draw..] {
                        draw.matrix = matrix.pre_concat(draw.matrix);
                        draw.opacity *= opacity;
                    }
                }
                Item::Line { line, is_backwards } => self.add(line.at(time), *is_backwards, budget)?,
                Item::Rect { place, size, radius, is_backwards } => {
                    let rect = Outline::rect(place.at(time), size.pair(time), radius.number(time));
                    self.add(rect, *is_backwards, budget)?;
                }
                Item::Oval { place, size, is_backwards } => {
                    self.add(Outline::oval(place.at(time), size.pair(time)), *is_backwards, budget)?;
                }
                Item::Star(star) => {
                    let inner = star.inner.as_ref();
                    let outline = Outline::star(&Star {
                        middle: star.place.at(time),
                        corners: star.corners.number(time).min(CORNERS),
                        turn: star.turn.number(time),
                        radius: star.radius.number(time),
                        roundness: star.roundness.share(time),
                        inner: inner.map(|[radius, roundness]| (radius.number(time), roundness.share(time))),
                    });
                    self.add(outline, star.is_backwards, budget)?;
                }
                Item::Fill { .. } | Item::Stroke(_) => {
                    budget.items(self.shapes.len() - first)?;
                    let shapes = (first..self.shapes.len()).map(|index| (index, self.shapes[index].matrix)).collect();
                    self.draws.push(Draw { item, shapes, matrix: Transform::identity(), opacity: 1.0 });
                }
                Item::Trim(trim) => self.trim(trim, first),
                Item::Round(radius) => {
                    let radius = radius.number(time);
                    for outline in self.shapes[first..].iter_mut().flat_map(|shape| &mut shape.outlines) {
                        budget.points(outline.knots.len())?;
                        *outline = outline.rounded(radius);
                    }
                }
                Item::Repeat(repeat) => self.repeat(repeat, first, first_draw, budget)?,
            }
        }
        Ok(())
    }

    fn add(&mut self, outline: Outline, is_backwards: bool, budget: &mut Budget) -> Result<()> {
        budget.points(outline.knots.len())?;
        let outline = if is_backwards { outline.turned_around() } else { outline };
        self.shapes.push(Shape { outlines: vec![outline], matrix: Transform::identity() });
        Ok(())
    }

    fn trim(&mut self, trim: &Trim, first: usize) {
        let time = self.time;
        let (start, end) = (trim.start.share(time).clamp(0.0, 1.0), trim.end.share(time).clamp(0.0, 1.0));
        let (start, end) = (start.min(end), start.max(end));
        let shown = end - start;
        if shown >= 1.0 {
            return;
        }
        let from = (start + trim.offset.number(time) / 360.0).rem_euclid(1.0);
        let shapes = &mut self.shapes[first..];
        if shown <= 0.0 {
            shapes.iter_mut().for_each(|shape| shape.outlines.clear());
            return;
        }
        if !trim.is_joined {
            for shape in shapes {
                let mut parts = Vec::new();
                for outline in &shape.outlines {
                    let whole = outline.length();
                    let (from, to) = (from * whole, (from + shown) * whole);
                    outline.part(from, to, &mut parts);
                    if to > whole && !outline.is_closed {
                        outline.part(0.0, to - whole, &mut parts);
                    }
                }
                shape.outlines = parts;
            }
            return;
        }
        let whole: f32 = shapes.iter().flat_map(|shape| &shape.outlines).map(Outline::length).sum();
        let (from, to) = (from * whole, (from + shown) * whole);
        let mut before = 0.0;
        for shape in shapes {
            let mut parts = Vec::new();
            for outline in &shape.outlines {
                let length = outline.length();
                for start in [before, before + whole] {
                    let (from, to) = ((from - start).max(0.0), (to - start).min(length));
                    if from < to {
                        outline.part(from, to, &mut parts);
                    }
                }
                before += length;
            }
            shape.outlines = parts;
        }
    }

    fn repeat(&mut self, repeat: &Repeat, first: usize, first_draw: usize, budget: &mut Budget) -> Result<()> {
        let time = self.time;
        let copies = repeat.copies.number(time).ceil().clamp(0.0, COPIES) as usize;
        let (shapes, draws) = (self.shapes.split_off(first), self.draws.split_off(first_draw));
        let points: usize = shapes.iter().flat_map(|shape| &shape.outlines).map(|outline| outline.knots.len()).sum();
        let (offset, motion) = (repeat.offset.number(time), &repeat.motion);
        let ([x, y], [left, top]) = (motion.place.at(time), motion.anchor.pair(time));
        let ([wide, tall], turn) = (motion.scale.pair(time), motion.turn.number(time));
        let [from, to] = repeat.opacity.each_ref().map(|opacity| opacity.share(time));
        for copy in 0..copies {
            let copy = if repeat.is_last_above { copies - 1 - copy } else { copy };
            budget.points(points)?;
            budget.items(shapes.len() + draws.iter().map(|draw| draw.shapes.len() + 1).sum::<usize>())?;
            let times = copy as f32 + offset;
            let scale = [wide, tall].map(|side| (side / 100.0).max(0.0).powf(times));
            let matrix = Transform::from_translate(x * times + left, y * times + top)
                .pre_rotate(turn * times)
                .pre_scale(scale[0], scale[1])
                .pre_translate(-left, -top);
            let opacity = if copies > 1 { from + (to - from) * copy as f32 / (copies - 1) as f32 } else { from };
            let shift = self.shapes.len();
            self.shapes
                .extend(shapes.iter().cloned().map(|shape| Shape { matrix: matrix.pre_concat(shape.matrix), ..shape }));
            self.draws.extend(draws.iter().map(|draw| Draw {
                item: draw.item,
                shapes: draw.shapes.iter().map(|(index, matrix)| (index - first + shift, *matrix)).collect(),
                matrix: matrix.pre_concat(draw.matrix),
                opacity: draw.opacity * opacity.clamp(0.0, 1.0),
            }));
        }
        Ok(())
    }

    pub fn paint(&self, matrix: Transform, opacity: f32, picture: &mut Pixmap, budget: &mut Budget) -> Result<()> {
        for draw in self.draws.iter().rev() {
            let (matrix, opacity) = (matrix.pre_concat(draw.matrix), opacity * draw.opacity);
            if opacity <= 0.0 {
                continue;
            }
            let (mut path, mut length) = (PathBuilder::new(), 0.0);
            let dashes = match draw.item {
                Item::Stroke(stroke) => stroke.dash(self.time),
                _ => None,
            };
            for (index, matrix) in &draw.shapes {
                for outline in &self.shapes[*index].outlines {
                    budget.points(outline.knots.len())?;
                    outline.draw(*matrix, &mut path);
                    if dashes.is_some() {
                        length += outline.length() * matrix.get_scale().0.max(matrix.get_scale().1);
                    }
                }
            }
            let Some(path) = path.finish() else { continue };
            match draw.item {
                Item::Fill { color, opacity: own, rule } => {
                    let Some(paint) = paint(color, self.time, own.share(self.time) * opacity) else { continue };
                    if shows(path.bounds(), 0.0, matrix)? {
                        picture.fill_path(&path, &paint, *rule, matrix, None);
                    }
                }
                Item::Stroke(stroke) => {
                    let Some(paint) = paint(&stroke.color, self.time, stroke.opacity.share(self.time) * opacity) else {
                        continue;
                    };
                    let width = stroke.width.number(self.time);
                    // A sharp corner reaches furthest.
                    if width <= 0.0 || !shows(path.bounds(), width * stroke.miter, matrix)? {
                        continue;
                    }
                    let dash = dashes.filter(|(_, period)| length / period < DASHES).map(|(dash, _)| dash);
                    let (line_cap, line_join, miter_limit) = (stroke.cap, stroke.join, stroke.miter);
                    let stroke = Stroke { width, miter_limit, line_cap, line_join, dash };
                    picture.stroke_path(&path, &paint, &stroke, matrix, None);
                }
                _ => {}
            }
        }
        Ok(())
    }
}

fn paint(color: &Brush, time: f32, opacity: f32) -> Option<Paint<'static>> {
    Some(Paint { shader: color.shader(time, opacity).filter(|_| opacity > 0.0)?, ..Paint::default() })
}

impl StrokeItem {
    // With how long it is until the dashes begin again.
    fn dash(&self, time: f32) -> Option<(StrokeDash, f32)> {
        let mut lengths: Vec<_> = self.dashes.iter().map(|length| length.number(time).max(0.0)).collect();
        if lengths.len() % 2 == 1 {
            lengths.extend_from_within(..);
        }
        let period: f32 = lengths.iter().sum();
        let offset = self.dash_offset.number(time);
        Some((StrokeDash::new(lengths, offset).filter(|_| period > 0.0)?, period))
    }
}

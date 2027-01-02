use std::f32::consts::PI;

use tiny_skia::{PathBuilder, Point, Transform};

// How long the handles of a quarter of a circle are, for a radius of 1.
const ROUND: f32 = 0.552_284_8;

// A point of an outline. Both handles are relative to it.
#[derive(Clone, Copy, Debug, Default)]
pub struct Knot {
    pub at: [f32; 2],
    pub into: [f32; 2],
    pub out: [f32; 2],
}

#[derive(Clone, Debug, Default)]
pub struct Outline {
    pub knots: Vec<Knot>,
    pub is_closed: bool,
}

type Curve = [[f32; 2]; 4];

fn sum([x, y]: [f32; 2], [right, down]: [f32; 2]) -> [f32; 2] {
    [x + right, y + down]
}

fn way([x, y]: [f32; 2], to: [f32; 2]) -> [f32; 2] {
    [to[0] - x, to[1] - y]
}

fn mix(from: [f32; 2], to: [f32; 2], share: f32) -> [f32; 2] {
    [0, 1].map(|axis| from[axis] + (to[axis] - from[axis]) * share)
}

impl Knot {
    fn corner(x: f32, y: f32) -> Self {
        Self { at: [x, y], ..Self::default() }
    }

    fn is_corner(&self) -> bool {
        self.into == [0.0; 2] && self.out == [0.0; 2]
    }
}

pub struct Star {
    pub middle: [f32; 2],
    pub corners: f32,
    pub turn: f32,
    pub radius: f32,
    pub roundness: f32,
    // The radius and the roundness between two corners. Nothing for a polygon.
    pub inner: Option<(f32, f32)>,
}

impl Outline {
    pub fn rect([x, y]: [f32; 2], [width, height]: [f32; 2], radius: f32) -> Self {
        let (wide, tall) = (width.abs() / 2.0, height.abs() / 2.0);
        let radius = radius.clamp(0.0, wide.min(tall));
        let (left, top, right, bottom) = (x - wide, y - tall, x + wide, y + tall);
        let corners = [[right, top], [right, bottom], [left, bottom], [left, top]];
        if radius <= 0.0 {
            return Self { knots: corners.map(|[x, y]| Knot::corner(x, y)).to_vec(), is_closed: true };
        }
        // From the upper right corner on, clockwise. Each corner has a knot before it and one after it.
        let handle = radius * ROUND;
        let ways = [[1.0, 0.0], [0.0, 1.0], [-1.0, 0.0], [0.0, -1.0]];
        let knots = (0..4).flat_map(|index| {
            let (corner, [x, y], [next_x, next_y]) = (corners[index], ways[index], ways[(index + 1) % 4]);
            let before =
                Knot { at: sum(corner, [-x * radius, -y * radius]), out: [x * handle, y * handle], ..Knot::default() };
            let after = Knot {
                at: sum(corner, [next_x * radius, next_y * radius]),
                into: [-next_x * handle, -next_y * handle],
                ..Knot::default()
            };
            [before, after]
        });
        let mut knots: Vec<_> = knots.collect();
        // It starts below the first corner.
        knots.rotate_left(1);
        Self { knots, is_closed: true }
    }

    pub fn oval([x, y]: [f32; 2], [width, height]: [f32; 2]) -> Self {
        let (wide, tall) = (width.abs() / 2.0, height.abs() / 2.0);
        let knot = |across: f32, down: f32| {
            let handle = [-down * wide * ROUND, across * tall * ROUND];
            Knot { at: [x + across * wide, y + down * tall], into: handle.map(|side| -side), out: handle }
        };
        Self { knots: vec![knot(0.0, -1.0), knot(1.0, 0.0), knot(0.0, 1.0), knot(-1.0, 0.0)], is_closed: true }
    }

    // `corners` has to be limited already.
    pub fn star(star: &Star) -> Self {
        let corners = star.corners.max(0.0) as usize;
        let count = if star.inner.is_some() { corners * 2 } else { corners };
        let handle = |radius: f32, roundness: f32| PI * radius.abs() / (count as f32 * 2.0) * roundness;
        let knots = (0..count).map(|index| {
            let angle = (star.turn - 90.0).to_radians() + 2.0 * PI * index as f32 / count as f32;
            let (radius, roundness) = match star.inner {
                Some(inner) if index % 2 == 1 => inner,
                _ => (star.radius, star.roundness),
            };
            let (sin, cos) = angle.sin_cos();
            let handle = handle(radius, roundness) * if star.inner.is_some() { 2.0 } else { 1.0 };
            let out = [-sin * handle, cos * handle];
            Knot { at: sum(star.middle, [cos * radius, sin * radius]), into: out.map(|side| -side), out }
        });
        Self { knots: knots.collect(), is_closed: true }
    }

    pub fn turned_around(mut self) -> Self {
        self.knots.reverse();
        for knot in &mut self.knots {
            (knot.into, knot.out) = (knot.out, knot.into);
        }
        self
    }

    fn curves(&self) -> impl Iterator<Item = Curve> + Clone {
        let around = self.knots.iter().skip(1).chain(self.knots.first().filter(|_| self.is_closed));
        self.knots.iter().zip(around).map(|(from, to)| [from.at, sum(from.at, from.out), sum(to.at, to.into), to.at])
    }

    pub fn length(&self) -> f32 {
        self.curves().map(|curve| lengths(&curve)[STEPS]).sum()
    }

    // The part between two lengths. Past its end, a closed one goes on from its start.
    pub fn part(&self, from: f32, to: f32, parts: &mut Vec<Self>) {
        let (mut part, mut before) = (Self::default(), 0.0);
        let rounds = if self.is_closed { 2 } else { 1 };
        for curve in (0..rounds).flat_map(|_| self.curves()) {
            if before >= to {
                break;
            }
            let lengths = lengths(&curve);
            let whole = lengths[STEPS];
            if before + whole > from && whole > 0.0 {
                let (start, end) = (time_at(&lengths, from - before), time_at(&lengths, to - before));
                part.add(&cut(&curve, start, end));
            }
            before += whole;
        }
        if part.knots.len() > 1 {
            parts.push(part);
        }
    }

    fn add(&mut self, [from, out, into, to]: &Curve) {
        match self.knots.last_mut() {
            Some(last) => last.out = way(*from, *out),
            None => self.knots.push(Knot { at: *from, out: way(*from, *out), ..Knot::default() }),
        }
        self.knots.push(Knot { at: *to, into: way(*to, *into), ..Knot::default() });
    }

    // With round corners where two straight lines meet.
    pub fn rounded(&self, radius: f32) -> Self {
        let count = self.knots.len();
        if radius <= 0.0 || count < 3 {
            return self.clone();
        }
        let mut knots = Vec::with_capacity(count * 2);
        for (index, knot) in self.knots.iter().enumerate() {
            let is_end = !self.is_closed && (index == 0 || index == count - 1);
            if is_end || !knot.is_corner() {
                knots.push(*knot);
                continue;
            }
            let toward = |other: &Knot| {
                let [x, y] = way(knot.at, other.at);
                let length = x.hypot(y);
                let share = if length > 0.0 { (radius / length).min(0.5) } else { 0.0 };
                [x * share, y * share]
            };
            let (back, on) =
                (toward(&self.knots[(index + count - 1) % count]), toward(&self.knots[(index + 1) % count]));
            knots.push(Knot { at: sum(knot.at, back), out: back.map(|side| -side * ROUND), ..Knot::default() });
            knots.push(Knot { at: sum(knot.at, on), into: on.map(|side| -side * ROUND), ..Knot::default() });
        }
        Self { knots, is_closed: self.is_closed }
    }

    pub fn draw(&self, matrix: Transform, path: &mut PathBuilder) {
        let Some(first) = self.knots.first() else { return };
        let place = |[x, y]: [f32; 2]| {
            let mut point = Point::from_xy(x, y);
            matrix.map_point(&mut point);
            point
        };
        let start = place(first.at);
        path.move_to(start.x, start.y);
        for curve in self.curves() {
            let [from, out, into, to] = curve;
            let end = place(to);
            if from == out && into == to {
                path.line_to(end.x, end.y);
            } else {
                let (out, into) = (place(out), place(into));
                path.cubic_to(out.x, out.y, into.x, into.y, end.x, end.y);
            }
        }
        if self.is_closed {
            path.close();
        }
    }
}

const STEPS: usize = 16;

// How long a curve is up to each of its steps.
fn lengths(curve: &Curve) -> [f32; STEPS + 1] {
    let [from, out, into, to] = curve;
    if from == out && into == to {
        let [x, y] = way(*from, *to);
        return std::array::from_fn(|step| x.hypot(y) * step as f32 / STEPS as f32);
    }
    let (mut lengths, mut last) = ([0.0; STEPS + 1], *from);
    for step in 1..=STEPS {
        let next = cut(curve, 0.0, step as f32 / STEPS as f32)[3];
        let [x, y] = way(last, next);
        lengths[step] = lengths[step - 1] + x.hypot(y);
        last = next;
    }
    lengths
}

fn time_at(lengths: &[f32; STEPS + 1], length: f32) -> f32 {
    if length <= 0.0 {
        return 0.0;
    }
    if length >= lengths[STEPS] {
        return 1.0;
    }
    let step = lengths.partition_point(|until| *until < length).clamp(1, STEPS);
    let way = lengths[step] - lengths[step - 1];
    let part = if way > 0.0 { (length - lengths[step - 1]) / way } else { 0.0 };
    (step as f32 - 1.0 + part) / STEPS as f32
}

fn cut(curve: &Curve, from: f32, to: f32) -> Curve {
    // The first half of a curve that is split at `time`.
    let first = |[a, b, c, d]: Curve, time: f32| {
        let (ab, bc, cd) = (mix(a, b, time), mix(b, c, time), mix(c, d, time));
        let (abc, bcd) = (mix(ab, bc, time), mix(bc, cd, time));
        [a, ab, abc, mix(abc, bcd, time)]
    };
    let back = |[a, b, c, d]: Curve| [d, c, b, a];
    let start = if to < 1.0 { first(*curve, to) } else { *curve };
    if from <= 0.0 || to <= 0.0 {
        return start;
    }
    back(first(back(start), 1.0 - (from / to).min(1.0)))
}

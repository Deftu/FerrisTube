use tiny_skia::Transform;

use crate::outline::{Knot, Outline};

pub type Numbers = [f32; 4];

// Something that can change over time.
#[derive(Debug)]
pub enum Track<T> {
    Fixed(T),
    // In the order of their times, and never empty.
    Keys(Vec<Key<T>>),
}

#[derive(Debug)]
pub struct Key<T> {
    pub time: f32,
    pub from: T,
    pub to: T,
    // Jumps to the next one instead of going there.
    pub is_held: bool,
    // One for each number, in which the last one counts for all others.
    pub eases: Vec<Ease>,
    // The handles of the curve that a position follows, relative to both ends.
    pub bend: Option<[[f32; 2]; 2]>,
}

#[derive(Clone, Copy, Debug)]
pub struct Ease(pub [f32; 4]);

impl Ease {
    fn at(self, time: f32) -> f32 {
        let Self([x1, y1, x2, y2]) = self;
        let bezier = |a: f32, b: f32, t: f32| {
            let left = 1.0 - t;
            3.0 * left * left * t * a + 3.0 * left * t * t * b + t * t * t
        };
        let (mut low, mut high) = (0.0, 1.0);
        for _ in 0..14 {
            let middle = (low + high) / 2.0;
            if bezier(x1, x2, middle) < time { low = middle } else { high = middle }
        }
        bezier(y1, y2, low)
    }
}

pub trait Blend: Clone {
    // `share` says how far each number is on its way.
    fn blend(&self, to: &Self, share: impl Fn(usize) -> f32) -> Self;

    fn along(&self, _: &Self, _: [[f32; 2]; 2], _: f32) -> Option<Self> {
        None
    }
}

fn between(from: f32, to: f32, share: f32) -> f32 {
    from + (to - from) * share
}

impl Blend for Numbers {
    fn blend(&self, to: &Self, share: impl Fn(usize) -> f32) -> Self {
        std::array::from_fn(|index| between(self[index], to[index], share(index)))
    }

    fn along(&self, to: &Self, [out, into]: [[f32; 2]; 2], share: f32) -> Option<Self> {
        const STEPS: usize = 24;
        let at = |time: f32| {
            let left = 1.0 - time;
            [0, 1].map(|axis| {
                let (from, to) = (self[axis], to[axis]);
                left.powi(3) * from
                    + 3.0 * left * left * time * (from + out[axis])
                    + 3.0 * left * time * time * (to + into[axis])
                    + time.powi(3) * to
            })
        };
        let mut lengths = [0.0; STEPS + 1];
        let mut last = at(0.0);
        for step in 1..=STEPS {
            let next = at(step as f32 / STEPS as f32);
            lengths[step] = lengths[step - 1] + (next[0] - last[0]).hypot(next[1] - last[1]);
            last = next;
        }
        // Some curves go past their end, where the rest is a straight line.
        let wanted = lengths[STEPS] * share;
        if !(0.0..=1.0).contains(&share) || lengths[STEPS] <= f32::EPSILON {
            return None;
        }
        let step = lengths.partition_point(|length| *length < wanted).clamp(1, STEPS);
        let way = lengths[step] - lengths[step - 1];
        let part = if way > 0.0 { (wanted - lengths[step - 1]) / way } else { 0.0 };
        let [x, y] = at((step as f32 - 1.0 + part) / STEPS as f32);
        Some([x, y, self[2], self[3]])
    }
}

impl Blend for Outline {
    fn blend(&self, to: &Self, share: impl Fn(usize) -> f32) -> Self {
        let share = share(0);
        let mix = |from: [f32; 2], to: [f32; 2]| [0, 1].map(|axis| between(from[axis], to[axis], share));
        let knots = self.knots.iter().zip(&to.knots).map(|(from, to)| Knot {
            at: mix(from.at, to.at),
            into: mix(from.into, to.into),
            out: mix(from.out, to.out),
        });
        Self { knots: knots.collect(), is_closed: self.is_closed }
    }
}

// The stops of a gradient.
impl Blend for Vec<f32> {
    fn blend(&self, to: &Self, share: impl Fn(usize) -> f32) -> Self {
        let share = share(0);
        self.iter().zip(to).map(|(from, to)| between(*from, *to, share)).collect()
    }
}

impl<T: Blend> Track<T> {
    pub fn at(&self, time: f32) -> T {
        let keys = match self {
            Self::Fixed(value) => return value.clone(),
            Self::Keys(keys) => keys,
        };
        let index = keys.partition_point(|key| key.time <= time).saturating_sub(1);
        let (key, next) = (&keys[index], keys.get(index + 1));
        let Some(next) = next.filter(|next| time > key.time && !key.is_held && next.time > key.time) else {
            return key.from.clone();
        };
        let time = (time - key.time) / (next.time - key.time);
        let share = |index: usize| match key.eases.get(index).or(key.eases.last()) {
            Some(ease) => ease.at(time),
            None => time,
        };
        let bent = key.bend.and_then(|bend| key.from.along(&key.to, bend, share(0)));
        bent.unwrap_or_else(|| key.from.blend(&key.to, share))
    }
}

impl Track<Numbers> {
    pub fn number(&self, time: f32) -> f32 {
        self.at(time)[0]
    }

    // Of something in percent.
    pub fn share(&self, time: f32) -> f32 {
        self.number(time) / 100.0
    }

    pub fn pair(&self, time: f32) -> [f32; 2] {
        let [x, y, ..] = self.at(time);
        [x, y]
    }
}

#[derive(Debug)]
pub enum Place {
    Joined(Track<Numbers>),
    Split([Track<Numbers>; 2]),
}

impl Place {
    pub fn at(&self, time: f32) -> [f32; 2] {
        match self {
            Self::Joined(track) => track.pair(time),
            Self::Split([x, y]) => [x.number(time), y.number(time)],
        }
    }
}

// Where a layer or a group is, and how solid.
#[derive(Debug)]
pub struct Motion {
    pub anchor: Track<Numbers>,
    pub place: Place,
    pub scale: Track<Numbers>,
    pub turn: Track<Numbers>,
    pub skew: Track<Numbers>,
    pub skew_axis: Track<Numbers>,
    pub opacity: Track<Numbers>,
}

impl Motion {
    pub fn matrix(&self, time: f32) -> Transform {
        let ([x, y], [left, top]) = (self.place.at(time), self.anchor.pair(time));
        let [wide, tall] = self.scale.pair(time);
        let skew = self.skew.number(time);
        let turned = Transform::from_translate(x, y).pre_rotate(self.turn.number(time));
        let skewed = if skew == 0.0 {
            turned
        } else {
            let axis = self.skew_axis.number(time);
            let slant = Transform::from_skew((-skew.clamp(-85.0, 85.0)).to_radians().tan(), 0.0);
            turned.pre_rotate(-axis).pre_concat(slant).pre_rotate(axis)
        };
        skewed.pre_scale(wide / 100.0, tall / 100.0).pre_translate(-left, -top)
    }

    pub fn opacity(&self, time: f32) -> f32 {
        self.opacity.share(time).clamp(0.0, 1.0)
    }
}

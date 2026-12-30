use std::time::{Duration, Instant};

// How long it takes until nobody sees it move any more.
pub const SETTLE: Duration = Duration::from_millis(550);
// Guessed: how fast it gets there. More is stiffer.
const PULL: f32 = 18.0;
// Past the first and the last one, it only follows this much of the finger.
const GIVES: f32 = 0.3;
const MOST_GIVEN: f32 = 0.15;

// Where the Shorts are, in heights of the page: 0 is the one that was opened first, and 1 the one below it. A finger moves
// them, and once it lets go they glide on at its speed until one of them is in its place.
pub struct Strip {
    from: f32,
    to: f32,
    speed: f32,
    since: Instant,
    // Where it was when a finger caught it.
    held: Option<f32>,
}

impl Strip {
    pub fn new() -> Self {
        Self { from: 0.0, to: 0.0, speed: 0.0, since: Instant::now(), held: None }
    }

    pub fn put(&mut self, place: f32) {
        *self = Self { from: place, to: place, ..Self::new() };
    }

    pub fn is_held(&self) -> bool {
        self.held.is_some()
    }

    pub fn is_moving(&self) -> bool {
        self.held.is_some() || (self.from != self.to && self.since.elapsed() < SETTLE)
    }

    pub fn value(&self) -> f32 {
        let time = self.since.elapsed();
        if self.held.is_some() || time >= SETTLE {
            return self.to;
        }
        // A spring that comes to rest without swinging.
        let (time, way) = (time.as_secs_f32(), self.from - self.to);
        self.to + (way + (self.speed + PULL * way) * time) * (-PULL * time).exp()
    }

    pub fn hold(&mut self) {
        let value = self.value();
        self.put(value);
        self.held = Some(value);
    }

    // `way` is how far the finger is from where it caught it. `first` and `last` are the places that there are.
    pub fn drag(&mut self, way: f32, first: f32, last: f32) {
        let Some(held) = self.held else { return };
        let wanted = held - way;
        let over = wanted - wanted.clamp(first, last);
        self.to = wanted - over + (over * GIVES).clamp(-MOST_GIVEN, MOST_GIVEN);
        self.from = self.to;
    }

    // `speed` is the finger's own, in heights per second.
    pub fn let_go(&mut self, to: f32, speed: f32) {
        let from = self.value();
        // Faster, it would go past its place and come back.
        let most = PULL * (to - from).abs();
        *self = Self { from, to, speed: speed.clamp(-most, most), since: Instant::now(), held: None };
    }
}

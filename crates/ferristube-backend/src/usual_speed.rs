// Why the video plays at the speed it has.
pub struct UsualSpeed {
    // Goes on to the next video.
    pub chosen: f64,
    // For this video, which a channel's speed leaves alone then.
    pub is_picked: bool,
    pub of_channel: Option<f64>,
}

impl Default for UsualSpeed {
    fn default() -> Self {
        Self { chosen: 1.0, is_picked: false, of_channel: None }
    }
}

impl UsualSpeed {
    pub fn pick(&mut self, speed: f64) {
        self.chosen = speed;
        self.is_picked = true;
    }

    // For another video.
    pub fn forget(&mut self) {
        self.is_picked = false;
        self.of_channel = None;
    }

    // `usual` is what the person has chosen for every video. At 1, what was picked last goes on.
    pub fn speed(&self, usual: f64) -> f64 {
        self.of_channel.unwrap_or(if usual == 1.0 { self.chosen } else { usual })
    }

    // Once the channel is known, and when the saved speeds change. Returns the speed if that changes it.
    pub fn follow(&mut self, of_channel: Option<f64>, usual: f64) -> Option<f64> {
        if self.of_channel == of_channel {
            return None;
        }
        self.of_channel = of_channel;
        (!self.is_picked).then(|| self.speed(usual))
    }
}

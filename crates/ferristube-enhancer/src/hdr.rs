const PEAK: f32 = 10_000.0;
const HLG_PEAK: f32 = 1000.0;
const HLG_GAMMA: f32 = 1.2;
// The white of a video that is fitted into SDR, from ITU-R BT.2408.
const WHITE: f32 = 203.0;
const LUMA: [f32; 3] = [0.2627, 0.6780, 0.0593];
const TO_BT709: [[f32; 3]; 3] =
    [[1.660_491, -0.587_641, -0.072_85], [-0.124_55, 1.1329, -0.008_349], [-0.018_151, -0.100_579, 1.118_73]];

// What a picture's numbers stand for.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Light {
    Sdr,
    // The brightest the video gets, in nits.
    Pq { peak: f32 },
    Hlg,
}

// Fits an HDR picture into SDR, as the player's shader does on a display without HDR.
pub struct Tone {
    is_hlg: bool,
    source: f32,
    // Of the target, and where the curve of ITU-R BT.2390 begins. Both are parts of `source`.
    target: f32,
    knee: f32,
}

impl Tone {
    // Nothing for a picture that already is in SDR.
    pub fn new(light: Light) -> Option<Self> {
        let (peak, is_hlg) = match light {
            Light::Sdr => return None,
            Light::Pq { peak } => (peak, false),
            Light::Hlg => (HLG_PEAK, true),
        };
        let source = to_pq(peak);
        let target = to_pq(WHITE) / source;
        Some(Self { is_hlg, source, target, knee: (1.5 * target - 0.5).clamp(0.0, 1.0) })
    }

    // From 0 to 1 per colour in the video, and to 255 in the result.
    pub fn fit(&self, signal: [f32; 3]) -> [f32; 3] {
        let signal = signal.map(|part| part.clamp(0.0, 1.0));
        let nits = if self.is_hlg { from_hlg(signal) } else { signal.map(from_pq) };
        let brightest = nits.into_iter().fold(0.0, f32::max);
        let part = (to_pq(brightest) / self.source).min(1.0);
        let scale = if part > self.knee { from_pq(self.curve(part) * self.source) / brightest } else { 1.0 };
        TO_BT709.map(|row| {
            let light: f32 = row.iter().zip(nits).map(|(share, nits)| share * nits).sum();
            let light = (light * scale / WHITE).clamp(0.0, 1.0);
            255.0 * if light <= 0.003_130_8 { light * 12.92 } else { 1.055 * light.powf(1.0 / 2.4) - 0.055 }
        })
    }

    fn curve(&self, part: f32) -> f32 {
        let (knee, t) = (self.knee, (part - self.knee) / (1.0 - self.knee));
        let (t2, t3) = (t * t, t * t * t);
        (2.0 * t3 - 3.0 * t2 + 1.0) * knee + (t3 - 2.0 * t2 + t) * (1.0 - knee) + (3.0 * t2 - 2.0 * t3) * self.target
    }
}

fn from_pq(signal: f32) -> f32 {
    let power = signal.powf(1.0 / 78.84375);
    PEAK * ((power - 0.835_937_5).max(0.0) / (18.851_563 - 18.6875 * power)).powf(1.0 / 0.159_301_76)
}

fn to_pq(nits: f32) -> f32 {
    let power = (nits / PEAK).clamp(0.0, 1.0).powf(0.159_301_76);
    ((0.835_937_5 + 18.851_563 * power) / (1.0 + 18.6875 * power)).powf(78.84375)
}

fn from_hlg(signal: [f32; 3]) -> [f32; 3] {
    let scene = signal.map(|part| {
        if part <= 0.5 {
            part * part / 3.0
        } else {
            (((part - 0.559_910_7) / 0.178_832_77).exp() + 0.284_668_92) / 12.0
        }
    });
    let luminance: f32 = scene.iter().zip(LUMA).map(|(part, share)| part * share).sum();
    let scale = HLG_PEAK * luminance.max(0.000_001).powf(HLG_GAMMA - 1.0);
    scene.map(|part| part * scale)
}

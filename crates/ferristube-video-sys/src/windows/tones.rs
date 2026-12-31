use crate::colors::{Colors, Matrix, Transfer};

// What an HDR video calls white, from ITU-R BT.2408.
const WHITE: f32 = 203.0;
// The screen that HLG's own curve is made for.
const HLG_PEAK: f32 = 1000.0;

// How the numbers of a picture become ordinary colors, laid out as the shader reads it.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Tones {
    // Red, green and blue from luma, both parts of chroma and 1.
    pub rows: [[f32; 4]; 3],
    pub first: u32,
    is_hdr: u32,
    is_hlg: u32,
    source_peak: f32,
    source_signal: f32,
    target_signal: f32,
    knee: f32,
    pad: u32,
}

impl Tones {
    pub fn new(colors: Colors, is_ten_bit: bool) -> Self {
        let peak = match colors.transfer {
            Transfer::Pq { peak } => peak,
            Transfer::Hlg => HLG_PEAK,
            Transfer::Sdr => WHITE,
        };
        let (source_signal, target_signal) = (pq(peak), pq(WHITE));
        Self {
            rows: rows(colors, is_ten_bit),
            first: 0,
            is_hdr: colors.transfer.is_hdr().into(),
            is_hlg: (colors.transfer == Transfer::Hlg).into(),
            source_peak: peak,
            source_signal,
            target_signal,
            knee: if peak > WHITE { (1.5 * target_signal / source_signal - 0.5).max(0.0) } else { 1.0 },
            pad: 0,
        }
    }
}

fn rows(colors: Colors, is_ten_bit: bool) -> [[f32; 4]; 3] {
    let (red, blue) = match colors.matrix {
        Matrix::Bt601 => (0.299, 0.114),
        Matrix::Bt709 => (0.2126, 0.0722),
        Matrix::Bt2020 => (0.2627, 0.0593),
    };
    let green = 1.0 - red - blue;
    // P010 has its 10 bits at the upper end of 16.
    let (scale, middle) = if is_ten_bit { (65535.0 / (1023.0 * 64.0), 512.0 / 1023.0) } else { (1.0, 128.0 / 255.0) };
    let (luma, tint, black) = match (colors.is_full_range, is_ten_bit) {
        (true, _) => (1.0, 1.0, 0.0),
        (false, false) => (255.0 / 219.0, 255.0 / 224.0, 16.0 / 255.0),
        (false, true) => (1023.0 / 876.0, 1023.0 / 896.0, 64.0 / 1023.0),
    };
    let row = |u: f32, v: f32| {
        let (u, v) = (u * tint, v * tint);
        [luma * scale, u * scale, v * scale, -luma * black - (u + v) * middle]
    };
    [
        row(0.0, 2.0 * (1.0 - red)),
        row(-2.0 * blue * (1.0 - blue) / green, -2.0 * red * (1.0 - red) / green),
        row(2.0 * (1.0 - blue), 0.0),
    ]
}

fn pq(nits: f32) -> f32 {
    let power = (nits / 10_000.0).clamp(0.0, 1.0).powf(0.159_301_76);
    ((0.835_937_5 + 18.851_563 * power) / (1.0 + 18.6875 * power)).powf(78.84375)
}

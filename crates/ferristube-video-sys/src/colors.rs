// What a decoded picture's numbers stand for.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Colors {
    pub matrix: Matrix,
    pub transfer: Transfer,
    pub is_full_range: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Matrix {
    Bt601,
    Bt709,
    Bt2020,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Transfer {
    Sdr,
    // The brightest the video gets, in nits.
    Pq { peak: f32 },
    Hlg,
}

impl Transfer {
    pub fn is_hdr(self) -> bool {
        self != Self::Sdr
    }
}

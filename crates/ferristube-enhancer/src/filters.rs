use serde::{Deserialize, Serialize};

const STEP: f32 = 0.05;

// How the picture is changed. 1 changes nothing for the first three, and 0 for the last.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Filters {
    pub brightness: f32,
    pub contrast: f32,
    pub saturation: f32,
    pub sharpness: f32,
}

impl Default for Filters {
    fn default() -> Self {
        Self { brightness: 1.0, contrast: 1.0, saturation: 1.0, sharpness: 0.0 }
    }
}

impl Filters {
    // In steps that add up to what a percentage says, so that two of the same are equal.
    pub fn round(value: f32) -> f32 {
        ((value / STEP).round() * STEP * 100.0).round() / 100.0
    }
}

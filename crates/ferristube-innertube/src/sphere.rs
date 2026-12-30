use serde::{Deserialize, Serialize};
use serde_json::Value;

// How a video that goes all around the person is stored.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SphereFormat {
    // The file has the shape. Otherwise, the picture is like a map of the world.
    pub is_mesh: bool,
    pub eyes: Eyes,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Eyes {
    One,
    // With the left eye on the left.
    SideBySide,
    // With the left eye on top.
    Stacked,
}

impl SphereFormat {
    // Nothing for an ordinary video.
    pub(crate) fn read(format: &Value) -> Option<Self> {
        let projection = format["projectionType"].as_str()?;
        let is_mesh = projection.contains("MESH");
        if !is_mesh && !projection.contains("EQUIRECTANGULAR") {
            return None;
        }
        let layout = format["stereoLayout"].as_str().unwrap_or_default();
        let eyes = if layout.contains("LEFT_RIGHT") {
            Eyes::SideBySide
        } else if layout.contains("TOP_BOTTOM") || projection.contains("TOP_BOTTOM") {
            Eyes::Stacked
        } else {
            Eyes::One
        };
        Some(Self { is_mesh, eyes })
    }

    // The part of the picture for the left eye: left, top, width and height, as shares of the picture.
    pub fn left_eye(self) -> [f32; 4] {
        match self.eyes {
            Eyes::One => [0.0, 0.0, 1.0, 1.0],
            Eyes::SideBySide => [0.0, 0.0, 0.5, 1.0],
            Eyes::Stacked => [0.0, 0.0, 1.0, 0.5],
        }
    }
}

use std::sync::Arc;

// How a video that goes all around the person is wrapped onto what they look at.
#[derive(Clone, Debug)]
pub struct Sphere {
    pub surface: Surface,
    // The part of the picture for the left eye: left, top, width and height, as shares of the picture.
    pub eye: [f32; 4],
    pub pose: Pose,
}

// Where the front of the surface is turned to: what becomes of the directions to the right, up and back.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pose([[f32; 3]; 3]);

#[derive(Clone, Debug)]
pub enum Surface {
    // Like a map of the world. Left, top, width and height of the part that the picture covers.
    Globe { covers: [f32; 4] },
    Mesh(Mesh),
}

// Triangles around the person, who is at 0. X goes right, Y up, and -Z is the front.
#[derive(Clone, Debug)]
pub struct Mesh {
    // The place of each corner, then where that is in the eye's part of the picture, from the upper left.
    pub corners: Arc<[[f32; 5]]>,
    // Three for each triangle.
    pub indices: Arc<[u32]>,
}

// Where the person looks. All in degrees.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct View {
    // To the right.
    pub yaw: f32,
    // Up.
    pub pitch: f32,
    // How much shows along the longer side.
    pub field: f32,
}

// The directions of a view, each 1 long.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Axes {
    pub right: [f32; 3],
    pub up: [f32; 3],
    pub forward: [f32; 3],
}

impl Default for Pose {
    fn default() -> Self {
        Self([[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]])
    }
}

impl Pose {
    // In degrees: first to the left, then up, and then clockwise.
    pub fn new(yaw: f32, pitch: f32, roll: f32) -> Self {
        let view = View { yaw: -yaw, pitch, field: 0.0 };
        let Axes { right, up, forward } = view.axes();
        let (sin, cos) = roll.to_radians().sin_cos();
        let mix = |a: [f32; 3], b: [f32; 3], sin: f32| std::array::from_fn(|i| cos * a[i] + sin * b[i]);
        Self([mix(right, up, -sin), mix(up, right, sin), forward.map(|part| -part)])
    }

    fn undo(&self, way: [f32; 3]) -> [f32; 3] {
        self.0.map(|axis| axis.iter().zip(way).map(|(a, b)| a * b).sum())
    }
}

impl Sphere {
    // The view's directions, as the surface has them.
    pub fn axes(&self, view: View) -> Axes {
        let Axes { right, up, forward } = view.axes();
        let [right, up, forward] = [right, up, forward].map(|way| self.pose.undo(way));
        Axes { right, up, forward }
    }
}

impl View {
    fn axes(self) -> Axes {
        let (yaw_sin, yaw_cos) = self.yaw.to_radians().sin_cos();
        let (pitch_sin, pitch_cos) = self.pitch.to_radians().sin_cos();
        Axes {
            right: [yaw_cos, 0.0, yaw_sin],
            up: [-yaw_sin * pitch_sin, pitch_cos, yaw_cos * pitch_sin],
            forward: [yaw_sin * pitch_cos, pitch_sin, -yaw_cos * pitch_cos],
        }
    }

    // How far the end of the longer side is from the middle, at a distance of 1.
    pub fn reach(self) -> f32 {
        (self.field.to_radians() / 2.0).tan()
    }
}

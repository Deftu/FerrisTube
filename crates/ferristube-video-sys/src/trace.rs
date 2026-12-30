use std::f32::consts::PI;

use crate::sphere::{Axes, Mesh, Sphere, Surface, View};

type Way = [f32; 3];

// Which way each pixel of a view looks.
struct Rays {
    corner: Way,
    across: Way,
    down: Way,
}

impl Rays {
    fn new(axes: Axes, reach: f32, [width, height]: [usize; 2]) -> Self {
        let pixel = 2.0 * reach / width.max(height) as f32;
        let (left, top) = (-0.5 * pixel * (width as f32 - 1.0), 0.5 * pixel * (height as f32 - 1.0));
        let Axes { right, up, forward } = axes;
        Self {
            corner: std::array::from_fn(|i| forward[i] + left * right[i] + top * up[i]),
            across: right.map(|part| part * pixel),
            down: up.map(|part| -part * pixel),
        }
    }

    fn at(&self, x: usize, y: usize) -> Way {
        std::array::from_fn(|i| self.corner[i] + x as f32 * self.across[i] + y as f32 * self.down[i])
    }
}

impl Sphere {
    // Where each pixel of a view is in the picture, from 0 to 1 and row by row. Nothing where the picture has nothing.
    // The graphics card does the same for each frame, so this is only for a single one.
    pub fn trace(&self, view: View, size: [usize; 2]) -> Vec<Option<[f32; 2]>> {
        let rays = Rays::new(self.axes(view), view.reach(), size);
        let mut places = match &self.surface {
            Surface::Globe { covers } => {
                let pixels = (0..size[1]).flat_map(|y| (0..size[0]).map(move |x| (x, y)));
                pixels.map(|(x, y)| on_globe(rays.at(x, y), covers)).collect()
            }
            Surface::Mesh(mesh) => mesh.trace(&rays, size),
        };
        let [left, top, width, height] = self.eye;
        for [x, y] in places.iter_mut().flatten() {
            (*x, *y) = (left + x.clamp(0.0, 1.0) * width, top + y.clamp(0.0, 1.0) * height);
        }
        places
    }
}

fn on_globe([x, y, z]: Way, [left, top, width, height]: &[f32; 4]) -> Option<[f32; 2]> {
    let place = [0.5 + x.atan2(-z) / (2.0 * PI), 0.5 - y.atan2(x.hypot(z)) / PI];
    let place = [(place[0] - left) / width, (place[1] - top) / height];
    place.iter().all(|part| (0.0..=1.0).contains(part)).then_some(place)
}

impl Mesh {
    fn trace(&self, rays: &Rays, [width, height]: [usize; 2]) -> Vec<Option<[f32; 2]>> {
        let mut places = vec![None; width * height];
        for triangle in self.indices.as_chunks::<3>().0 {
            let corners = triangle.map(|index| self.corners.get(index as usize).copied().unwrap_or_default());
            let [a, b, c] = corners.map(|[x, y, z, ..]| [x, y, z]);
            let volume = dot(a, cross(b, c));
            if volume.abs() < 1e-9 {
                continue;
            }
            // How much of each corner is in a way. These change evenly from pixel to pixel.
            let shares = [cross(b, c), cross(c, a), cross(a, b)].map(|side| side.map(|part| part / volume));
            let [start, across, down] = [rays.corner, rays.across, rays.down].map(|way| shares.map(|it| dot(it, way)));
            for y in 0..height {
                let row: Way = std::array::from_fn(|i| start[i] + y as f32 * down[i]);
                for x in span(row, across, width) {
                    let share: Way = std::array::from_fn(|i| row[i] + x as f32 * across[i]);
                    let whole: f32 = share.iter().sum();
                    let mix =
                        |part: usize| share.iter().zip(&corners).map(|(share, corner)| share * corner[part]).sum();
                    let [u, v]: [f32; 2] = [mix(3), mix(4)];
                    places[y * width + x] = Some([u / whole, v / whole]);
                }
            }
        }
        places
    }
}

// The pixels of a row where none of the three shares is below 0.
fn span(row: Way, across: Way, width: usize) -> std::ops::Range<usize> {
    let (mut from, mut to) = (0.0_f32, width as f32);
    for (start, step) in row.into_iter().zip(across) {
        // Two triangles that share a side both have the pixels on it, so that none is left out.
        let start = start + 1e-6;
        if step > 0.0 {
            from = from.max((-start / step).ceil());
        } else if step < 0.0 {
            to = to.min((-start / step).floor() + 1.0);
        } else if start < 0.0 {
            return 0..0;
        }
    }
    if from < to { from as usize..to as usize } else { 0..0 }
}

fn cross([a, b, c]: Way, [x, y, z]: Way) -> Way {
    [b * z - c * y, c * x - a * z, a * y - b * x]
}

fn dot(a: Way, b: Way) -> f32 {
    a.iter().zip(b).map(|(a, b)| a * b).sum()
}

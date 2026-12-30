use ferristube_video_sys::{Axes, Surface};
use gpui_renderer_d3d11::{SphereLook, SphereSurface, SphereView};

use crate::Seen;

// Nothing is copied here but a few numbers.
pub fn look(seen: &Seen) -> SphereLook {
    let Axes { right, up, forward } = seen.sphere.axes(seen.view);
    SphereLook {
        surface: match &seen.sphere.surface {
            Surface::Globe { covers } => SphereSurface::Globe { covers: *covers },
            Surface::Mesh(mesh) => SphereSurface::Mesh { corners: mesh.corners.clone(), indices: mesh.indices.clone() },
        },
        eye: seen.sphere.eye,
        view: SphereView { right, up, forward, reach: seen.view.reach() },
    }
}

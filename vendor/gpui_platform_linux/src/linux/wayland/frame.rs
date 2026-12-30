// Written for FerrisTube. See PATCHES.md.
use std::{
    fs::File,
    io::Write as _,
    os::fd::{AsFd as _, FromRawFd as _},
};

use anyhow::{Context as _, Result};
use gpui::{CursorStyle, Pixels, ResizeEdge, Size, Tiling};
use wayland_backend::client::ObjectId;
use wayland_client::{
    Proxy as _,
    protocol::{wl_buffer, wl_shm, wl_subsurface, wl_surface},
};
use wayland_protocols::wp::viewporter::client::wp_viewport;

use crate::linux::Globals;

/// Of the window's corners.
pub(super) const RADIUS: i32 = 12;
// How far the shadow goes, and how much of it takes the mouse.
const MARGIN: i32 = 24;
const GRIP: i32 = 10;
const CORNER: i32 = MARGIN + RADIUS;
// Pixels of the shadow's pictures for each unit of the desktop.
const DENSITY: i32 = 2;

const EDGES: [ResizeEdge; 8] = [
    ResizeEdge::TopLeft,
    ResizeEdge::TopRight,
    ResizeEdge::BottomLeft,
    ResizeEdge::BottomRight,
    ResizeEdge::Top,
    ResizeEdge::Bottom,
    ResizeEdge::Left,
    ResizeEdge::Right,
];

/// The shadow around a window that the desktop draws no frame for, which is also where the mouse
/// resizes it. It's made of surfaces below the window's own, so nothing inside has to know.
pub(super) struct Frame {
    pieces: Vec<Piece>,
    placed: Option<(Size<i32>, Tiling)>,
}

struct Piece {
    edge: ResizeEdge,
    surface: wl_surface::WlSurface,
    subsurface: wl_subsurface::WlSubsurface,
    viewport: wp_viewport::WpViewport,
    buffer: wl_buffer::WlBuffer,
}

impl Frame {
    /// None if the desktop can't place surfaces below others or stretch them.
    pub(super) fn new(globals: &Globals, window: &wl_surface::WlSurface) -> Result<Option<Self>> {
        let (Some(subcompositor), Some(viewporter)) = (&globals.subcompositor, &globals.viewporter)
        else {
            return Ok(None);
        };
        let mut samples = Vec::new();
        let mut places = Vec::with_capacity(EDGES.len());
        for edge in EDGES {
            let (width, height) = picture_size(edge);
            places.push((samples.len() as i32, width, height));
            draw(edge, width, height, &mut samples);
        }
        let file = shared(&samples).context("sharing a window's shadow")?;
        let pool = globals.shm.create_pool(file.as_fd(), samples.len() as i32, &globals.qh, ());
        let pieces = EDGES.into_iter().zip(places).map(|(edge, (offset, width, height))| {
            let surface = globals.compositor.create_surface(&globals.qh, ());
            let subsurface = subcompositor.get_subsurface(&surface, window, &globals.qh, ());
            subsurface.place_below(window);
            Piece {
                edge,
                subsurface,
                viewport: viewporter.get_viewport(&surface, &globals.qh, ()),
                surface,
                buffer: pool.create_buffer(
                    offset,
                    width,
                    height,
                    width * 4,
                    wl_shm::Format::Argb8888,
                    &globals.qh,
                    (),
                ),
            }
        });
        let pieces = pieces.collect();
        // The buffers keep the memory.
        pool.destroy();
        Ok(Some(Self { pieces, placed: None }))
    }

    /// Shows with the window's next frame. A side that touches the edge of the screen has no shadow.
    pub(super) fn place(&mut self, globals: &Globals, size: Size<Pixels>, tiling: Tiling) {
        let size = size.map(|side| f32::from(side) as i32);
        if self.placed == Some((size, tiling)) {
            return;
        }
        self.placed = Some((size, tiling));
        for piece in &self.pieces {
            if is_tiled(piece.edge, tiling) {
                piece.surface.attach(None, 0, 0);
                piece.surface.commit();
                continue;
            }
            let (x, y, width, height) = place(piece.edge, size);
            piece.subsurface.set_position(x, y);
            piece.viewport.set_destination(width, height);
            piece.surface.attach(Some(&piece.buffer), 0, 0);
            piece.surface.damage_buffer(0, 0, i32::MAX, i32::MAX);
            let region = globals.compositor.create_region(&globals.qh, ());
            let (left, top, right, bottom) = sides(piece.edge);
            let (from_x, to_x) = grip(left, right, width);
            let (from_y, to_y) = grip(top, bottom, height);
            region.add(from_x, from_y, to_x - from_x, to_y - from_y);
            piece.surface.set_input_region(Some(&region));
            region.destroy();
            piece.surface.commit();
        }
    }

    pub(super) fn edge(&self, surface: &ObjectId) -> Option<ResizeEdge> {
        self.pieces.iter().find(|piece| piece.surface.id() == *surface).map(|piece| piece.edge)
    }
}

impl Drop for Frame {
    fn drop(&mut self) {
        for piece in &self.pieces {
            piece.viewport.destroy();
            piece.subsurface.destroy();
            piece.surface.destroy();
            piece.buffer.destroy();
        }
    }
}

/// The mouse's sign over a part of the frame.
pub(super) fn cursor(edge: ResizeEdge) -> CursorStyle {
    match edge {
        ResizeEdge::Top | ResizeEdge::Bottom => CursorStyle::ResizeUpDown,
        ResizeEdge::Left | ResizeEdge::Right => CursorStyle::ResizeLeftRight,
        ResizeEdge::TopLeft | ResizeEdge::BottomRight => CursorStyle::ResizeUpLeftDownRight,
        ResizeEdge::TopRight | ResizeEdge::BottomLeft => CursorStyle::ResizeUpRightDownLeft,
    }
}

/// Whether the window stands free, and so has round corners.
pub(super) fn is_free(tiling: Tiling) -> bool {
    !(tiling.top || tiling.bottom || tiling.left || tiling.right)
}

// Left, top, right, bottom.
fn sides(edge: ResizeEdge) -> (bool, bool, bool, bool) {
    use ResizeEdge::*;
    (
        matches!(edge, Left | TopLeft | BottomLeft),
        matches!(edge, Top | TopLeft | TopRight),
        matches!(edge, Right | TopRight | BottomRight),
        matches!(edge, Bottom | BottomLeft | BottomRight),
    )
}

fn is_tiled(edge: ResizeEdge, tiling: Tiling) -> bool {
    let (left, top, right, bottom) = sides(edge);
    left && tiling.left || top && tiling.top || right && tiling.right || bottom && tiling.bottom
}

// Where a piece is, seen from the window's upper left corner, and how large.
fn place(edge: ResizeEdge, window: Size<i32>) -> (i32, i32, i32, i32) {
    let (left, top, right, bottom) = sides(edge);
    let along = |before: bool, after: bool, length: i32| match (before, after, is_corner(edge)) {
        (true, _, true) => (-MARGIN, CORNER),
        (_, true, true) => (length - RADIUS, CORNER),
        (true, _, false) => (-MARGIN, MARGIN),
        (_, true, false) => (length, MARGIN),
        _ => (RADIUS, (length - 2 * RADIUS).max(1)),
    };
    let (x, width) = along(left, right, window.width);
    let (y, height) = along(top, bottom, window.height);
    (x, y, width, height)
}

// The part of a piece's length that is close enough to the window.
fn grip(before: bool, after: bool, length: i32) -> (i32, i32) {
    match (before, after) {
        (true, _) => (MARGIN - GRIP, length),
        (_, true) => (0, length - (MARGIN - GRIP)),
        _ => (0, length),
    }
}

fn is_corner(edge: ResizeEdge) -> bool {
    let (left, top, right, bottom) = sides(edge);
    (left || right) && (top || bottom)
}

// A side is as thin as it can be, because it's stretched.
fn picture_size(edge: ResizeEdge) -> (i32, i32) {
    let (left, _, right, _) = sides(edge);
    if is_corner(edge) {
        (CORNER * DENSITY, CORNER * DENSITY)
    } else if left || right {
        (MARGIN * DENSITY, 1)
    } else {
        (1, MARGIN * DENSITY)
    }
}

fn draw(edge: ResizeEdge, width: i32, height: i32, samples: &mut Vec<u8>) {
    let (left, top, right, bottom) = sides(edge);
    // How far a pixel is from the line where the round corners begin, away from the window's middle.
    let beyond = |before: bool, after: bool, at: i32, length: i32| {
        let from_start = (at as f32 + 0.5) / DENSITY as f32;
        let from_end = (length - at) as f32 / DENSITY as f32 - 0.5 / DENSITY as f32;
        // A side's picture ends at the window, and a corner's where the round part does.
        let rest = if is_corner(edge) { 0.0 } else { RADIUS as f32 };
        match (before, after) {
            (true, _) => from_end + rest,
            (_, true) => from_start + rest,
            _ => 0.0,
        }
    };
    for y in 0..height {
        for x in 0..width {
            let (x, y) = (beyond(left, right, x, width), beyond(top, bottom, y, height));
            let distance = x.hypot(y) - RADIUS as f32;
            // None below the window itself, which can let it through. The edge pixels are only partly covered.
            let alpha = darkness(distance) * (2.0 * distance + 1.5).clamp(0.0, 1.0);
            // Black, with the alpha last in memory.
            samples.extend([0, 0, 0, (alpha * 255.0).round() as u8]);
        }
    }
}

fn darkness(distance: f32) -> f32 {
    let line = if distance < 1.0 { 0.08 } else { 0.0 };
    let shadow = 0.28 * (-(distance.max(0.0) / 9.0).powi(2)).exp();
    line + shadow
}

fn shared(samples: &[u8]) -> Result<File> {
    // SAFETY: the name ends with a zero, and the descriptor is new and only owned here.
    let mut file = unsafe {
        let descriptor = libc::memfd_create(c"window-shadow".as_ptr(), libc::MFD_CLOEXEC);
        if descriptor < 0 {
            return Err(std::io::Error::last_os_error().into());
        }
        File::from_raw_fd(descriptor)
    };
    file.write_all(samples)?;
    Ok(file)
}

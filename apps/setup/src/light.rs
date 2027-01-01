use std::sync::Arc;

use gpui::{DevicePixels, RenderImage, Rgba, Size, rgba};
use image::{Frame, RgbaImage};

const CENTER: Rgb = Rgb { color: 0xf4511e, alpha: 1.0 / 3.0 };
const EDGE: Rgb = Rgb { color: 0xff0033, alpha: 2.0 / 15.0 };
// How far out from the middle the second colour is.
const EDGE_AT: f32 = 0.55;

// An ellipse, in shares of the window.
const CENTER_Y: f32 = 0.15;
const WIDTH: f32 = 0.6;
const HEIGHT: f32 = 0.55;

const STEPS: usize = 1024;

#[derive(Clone, Copy)]
struct Rgb {
    color: u32,
    alpha: f32,
}

// The share of the window's height that the light reaches down to.
pub const DEPTH: f32 = CENTER_Y + HEIGHT;

// The light behind the title, on the colour of the window. It's made for the pixels of the display and has a little
// noise, because so dark a gradient would show bands.
pub fn light(window: Size<DevicePixels>, background: Rgba) -> Arc<RenderImage> {
    let (width, all) = (window.width.0.max(1) as u32, window.height.0.max(1) as f32);
    let height = (all * DEPTH).ceil() as u32;
    let steps = steps(background);
    let (half, middle) = (width as f32 / 2.0, all * CENTER_Y);
    let (wide, high) = (width as f32 * WIDTH, all * HEIGHT);
    let mut pixels = Vec::with_capacity(width as usize * height as usize * 4);
    for y in 0..height {
        let down = ((y as f32 + 0.5 - middle) / high).powi(2);
        for x in 0..width {
            let across = (x as f32 + 0.5 - half) / wide;
            let distance = (across * across + down).sqrt().min(1.0);
            let color = steps[(distance * (STEPS - 1) as f32) as usize];
            let noise = noise(x as f32, y as f32);
            // GPUI's images have blue first.
            pixels.extend_from_slice(&color.map(|part| (part + noise) as u8));
            pixels.push(u8::MAX);
        }
    }
    let image = RgbaImage::from_raw(width, height, pixels).expect("there are four bytes for each pixel");
    Arc::new(RenderImage::new(vec![Frame::new(image)]))
}

// Blue, green and red from the middle of the light to its end, from 0 to 255.
fn steps(background: Rgba) -> Vec<[f32; 3]> {
    let parts = |light: Rgb| {
        let color = rgba(light.color << 8);
        [color.b, color.g, color.r].map(|part| part * light.alpha)
    };
    let (center, edge) = (parts(CENTER), parts(EDGE));
    let behind = [background.b, background.g, background.r];
    (0..STEPS)
        .map(|step| {
            let at = step as f32 / (STEPS - 1) as f32;
            let (from, to, share) = if at < EDGE_AT {
                ((center, CENTER.alpha), (edge, EDGE.alpha), at / EDGE_AT)
            } else {
                ((edge, EDGE.alpha), ([0.0; 3], 0.0), (at - EDGE_AT) / (1.0 - EDGE_AT))
            };
            let between = |from: f32, to: f32| from + (to - from) * share;
            let alpha = between(from.1, to.1);
            [0, 1, 2].map(|part| (between(from.0[part], to.0[part]) + behind[part] * (1.0 - alpha)) * 255.0)
        })
        .collect()
}

// From 0 to 1, and spread so evenly that nobody sees a pattern.
fn noise(x: f32, y: f32) -> f32 {
    (52.982_918 * (0.067_110_56 * x + 0.005_837_15 * y).fract()).fract()
}

use ferristube_innertube::Storyboard;
use gpui::{Bounds, ContentMask, Corners, Pixels, Size, Window, point, px, size};

use crate::storyboard::Picture;

// A row of a video's pictures, for precise seeking.
#[derive(Clone, Copy, Debug)]
pub struct Film {
    // The seconds between two pictures.
    pub interval: f64,
    pub tile: Size<f32>,
}

// Without a picture, its place stays dark.
pub struct FilmPicture {
    pub time: f64,
    pub picture: Option<Picture>,
}

impl Film {
    // Nothing for a video without pictures.
    pub fn new(storyboard: &Storyboard, height: f32) -> Option<Self> {
        let tile = storyboard.tile(0.0, u32::MAX)?;
        let width = height * tile.width as f32 / tile.height as f32;
        Some(Self { interval: storyboard.interval(u32::MAX)?, tile: size(width, height) })
    }

    pub fn seconds(&self, distance: f32) -> f64 {
        f64::from(distance / self.tile.width) * self.interval
    }

    pub fn distance(&self, seconds: f64) -> f32 {
        (seconds / self.interval) as f32 * self.tile.width
    }

    // What the pictures in a row around this time are of.
    pub fn times(&self, time: f64, width: f32) -> impl Iterator<Item = f64> + use<> {
        let (middle, interval) = ((time / self.interval).round() as i64, self.interval);
        let half = (width / self.tile.width / 2.0).ceil() as i64 + 1;
        ((middle - half).max(0)..=middle + half).map(move |index| index as f64 * interval)
    }

    // With this time in the middle.
    pub fn paint(&self, pictures: &[FilmPicture], time: f64, bounds: Bounds<Pixels>, window: &mut Window) {
        window.with_content_mask(Some(ContentMask { bounds }), |window| {
            for one in pictures {
                let Some(picture) = &one.picture else { continue };
                let left = bounds.center().x + px(self.distance(one.time - time) - self.tile.width / 2.0);
                let area = Bounds::new(point(left, bounds.top()), size(px(self.tile.width), px(self.tile.height)));
                picture.paint(area, Corners::default(), window);
            }
        });
    }
}

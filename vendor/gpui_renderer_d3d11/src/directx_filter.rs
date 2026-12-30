// Written for FerrisTube. See PATCHES.md.
use std::{any::Any, sync::Arc};

use gpui::VideoFilter;
use parking_lot::Mutex;

/// Draws a video with changed colours. A [`gpui::VideoSource`] asks for it by giving this as the
/// `keepalive` of its frames.
pub struct FilteredVideo {
    pub(crate) filter: VideoFilter,
    frame: Mutex<Option<Arc<dyn Any + Send + Sync>>>,
}

impl FilteredVideo {
    /// A video that `filter` changes.
    pub fn new(filter: VideoFilter) -> Self {
        Self {
            filter,
            frame: Mutex::new(None),
        }
    }

    /// Keeps what the current frame needs alive, in place of the frame before it.
    pub fn hold(&self, keepalive: Arc<dyn Any + Send + Sync>) {
        *self.frame.lock() = Some(keepalive);
    }
}

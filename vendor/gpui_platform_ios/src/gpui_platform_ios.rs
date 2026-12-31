// Changed for FerrisTube. See PATCHES.md.
#![cfg(target_os = "ios")]
//! Native iOS platform support for GPUI.
//!
//! This crate connects GPUI to UIKit, CoreText, and Metal through the shared
//! Apple renderer. It owns iOS application lifecycle, windowing, native
//! text input, safe-area and keyboard insets, and raw touch delivery.

pub mod ios;

pub use ios::{IosPlatform, Way, current_platform, hold_orientation, keep_gestures};

#[cfg(target_os = "android")]
mod android;
mod colors;
mod decoders;
mod hdr_codec;
#[cfg(target_os = "ios")]
mod ios;
#[cfg(target_os = "linux")]
mod linux;
#[cfg(any(target_os = "macos", target_os = "ios"))]
mod macos;
#[cfg(not(windows))]
mod no_watcher;
#[cfg(not(windows))]
mod software;
mod sphere;
mod trace;
mod visible;
mod watch;
#[cfg(windows)]
mod windows;

#[cfg(target_os = "android")]
pub use android::{Gpu, HdrDecoders, Texture, usual_adapter};
pub use colors::{Colors, Matrix, Transfer};
pub use decoders::{GOES_BY_HARDWARE, hardware_decoder};
pub use hdr_codec::HdrCodec;
#[cfg(target_os = "linux")]
pub use linux::{Buffers, Gpu, HdrDecoders, Plane, Planes, Texture, usual_adapter};
#[cfg(any(target_os = "macos", target_os = "ios"))]
pub use macos::{Gpu, HdrDecoders, Texture, usual_adapter};
#[cfg(not(windows))]
pub use no_watcher::{CAN_WATCH, Watcher};
pub use sphere::{Axes, Mesh, Pose, Sphere, Surface, View};
pub use visible::Visible;
pub use watch::{CutCause, CutOut, CutOutSink, Looks, MOST_WATCHED_AREAS, Viewer, Watch, WatchedArea};
#[cfg(windows)]
pub use windows::{CAN_WATCH, Gpu, HdrDecoders, Texture, Watcher, usual_adapter};

#[cfg(not(any(windows, target_os = "linux", target_os = "macos", target_os = "ios", target_os = "android")))]
compile_error!("video isn't supported on this platform yet");

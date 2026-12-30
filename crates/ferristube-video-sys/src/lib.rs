#[cfg(target_os = "android")]
mod android;
mod colors;
mod decoders;
mod hdr_codec;
#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(not(windows))]
mod software;
mod sphere;
mod trace;
#[cfg(windows)]
mod windows;

#[cfg(target_os = "android")]
pub use android::{Gpu, HdrDecoders, Texture};
pub use colors::{Colors, Matrix, Transfer};
pub use decoders::hardware_decoder;
pub use hdr_codec::HdrCodec;
#[cfg(target_os = "linux")]
pub use linux::{Buffers, Gpu, HdrDecoders, Plane, Planes, Texture};
#[cfg(target_os = "macos")]
pub use macos::{Gpu, HdrDecoders, Texture};
pub use sphere::{Axes, Mesh, Pose, Sphere, Surface, View};
#[cfg(windows)]
pub use windows::{Gpu, HdrDecoders, Texture};

#[cfg(not(any(windows, target_os = "linux", target_os = "macos", target_os = "android")))]
compile_error!("video isn't supported on this platform yet");

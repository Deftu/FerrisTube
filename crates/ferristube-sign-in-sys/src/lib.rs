#[cfg(not(target_os = "android"))]
mod window;

#[cfg(not(target_os = "android"))]
pub use window::sign_in;

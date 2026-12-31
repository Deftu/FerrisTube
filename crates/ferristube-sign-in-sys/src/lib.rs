#[cfg(target_os = "ios")]
mod ios;
#[cfg(not(any(target_os = "android", target_os = "ios")))]
mod window;

#[cfg(target_os = "ios")]
pub use ios::sign_in;
#[cfg(not(any(target_os = "android", target_os = "ios")))]
pub use window::sign_in;

#[cfg(target_os = "android")]
mod android;
#[cfg(not(any(target_os = "android", target_os = "ios")))]
mod browser;
#[cfg(target_os = "ios")]
mod ios;
#[cfg(target_os = "macos")]
mod keychain;
#[cfg(windows)]
mod names;
#[cfg(target_os = "linux")]
#[path = "names_unsupported.rs"]
mod names;
#[cfg(target_os = "macos")]
mod sealed;
#[cfg(not(any(target_os = "macos", target_os = "android", target_os = "ios")))]
mod vault;
mod window;

#[cfg(target_os = "android")]
pub use android::{Order, delete, delete_all, load, save, sign_in, sign_in_with};
#[cfg(not(any(target_os = "android", target_os = "ios")))]
pub use browser::{Order, sign_in_with};
#[cfg(target_os = "ios")]
pub use ios::{Order, delete, delete_all, load, save, sign_in_with};
#[cfg(target_os = "macos")]
pub use keychain::{delete, delete_all, load, save};
#[cfg(not(any(target_os = "macos", target_os = "android", target_os = "ios")))]
pub use vault::{delete, delete_all, load, save};
#[cfg(not(target_os = "android"))]
pub use window::sign_in;
pub use window::{WINDOW_IS_IN_APP, WINDOW_NEEDS, WINDOW_TAKES_PASSKEYS, lacks_libraries, window_program};

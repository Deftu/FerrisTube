#[cfg(target_os = "android")]
mod android;
#[cfg(target_os = "macos")]
mod keychain;
#[cfg(windows)]
mod names;
#[cfg(target_os = "linux")]
#[path = "names_unsupported.rs"]
mod names;
mod page;
#[cfg(target_os = "macos")]
mod sealed;
#[cfg(not(any(target_os = "macos", target_os = "android")))]
mod vault;
#[cfg(not(target_os = "android"))]
mod window;

#[cfg(target_os = "android")]
pub use android::{delete, delete_all, load, save, sign_in};
#[cfg(target_os = "macos")]
pub use keychain::{delete, delete_all, load, save};
pub use page::{SignIn, SignInPage};
#[cfg(not(any(target_os = "macos", target_os = "android")))]
pub use vault::{delete, delete_all, load, save};
#[cfg(not(target_os = "android"))]
pub use window::sign_in;

#[cfg(target_os = "android")]
mod android;
#[cfg(not(target_os = "android"))]
mod browser;
#[cfg(not(target_os = "android"))]
mod cookies;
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
pub use android::{Order, delete, delete_all, load, save, sign_in, sign_in_with};
#[cfg(not(target_os = "android"))]
pub use browser::{Order, sign_in_with};
#[cfg(target_os = "macos")]
pub use keychain::{delete, delete_all, load, save};
pub use page::{Offer, SignIn, SignInPage, WINDOW_TAKES_PASSKEYS};
#[cfg(not(any(target_os = "macos", target_os = "android")))]
pub use vault::{delete, delete_all, load, save};
#[cfg(not(target_os = "android"))]
pub use window::sign_in;

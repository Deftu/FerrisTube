#[cfg(target_os = "android")]
mod android;
#[cfg(windows)]
mod names;
#[cfg(not(any(windows, target_os = "android")))]
#[path = "names_unsupported.rs"]
mod names;
mod page;
#[cfg(not(target_os = "android"))]
mod vault;
#[cfg(not(target_os = "android"))]
mod window;

#[cfg(target_os = "android")]
pub use android::{delete, delete_all, load, save, sign_in};
pub use page::{SignIn, SignInPage};
#[cfg(not(target_os = "android"))]
pub use vault::{delete, delete_all, load, save};
#[cfg(not(target_os = "android"))]
pub use window::sign_in;

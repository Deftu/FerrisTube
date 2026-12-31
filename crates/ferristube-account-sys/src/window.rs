use std::env::current_exe;
use std::io;
use std::path::PathBuf;
use std::process::ExitStatus;

#[cfg(target_os = "linux")]
use anyhow::Result;
#[cfg(target_os = "linux")]
use ferristube_sign_in_page::{SignIn, SignInPage};
#[cfg(any(windows, target_os = "macos", target_os = "ios"))]
pub use ferristube_sign_in_sys::sign_in;

// Only Windows lets programs that aren't browsers ask for the passkeys of any site.
pub const WINDOW_TAKES_PASSKEYS: bool = cfg!(windows);
// Then the page opens over the app, in the same process.
pub const WINDOW_IS_IN_APP: bool = cfg!(any(target_os = "android", target_os = "ios"));
// For whoever can't open it. Elsewhere it comes with the system.
pub const WINDOW_NEEDS: &str = "FerrisTube's own window needs WebKitGTK 4.1. Its package is libwebkit2gtk-4.1-0 on \
                                Debian and Ubuntu, webkit2gtk4.1 on Fedora, and webkit2gtk-4.1 on Arch.";
// What the system's loader ends a program with if it can't start it.
const NOT_LOADED: i32 = 127;

// The app doesn't link to what the window needs there, so it can't show one.
#[cfg(target_os = "linux")]
pub fn sign_in(_: SignInPage) -> Result<SignIn> {
    Ok(SignIn::NoWindow)
}

// The one that shows the window. It's the app itself, except on Linux: there the window needs libraries that many
// computers don't have, and the app has to start without them.
pub fn window_program() -> io::Result<PathBuf> {
    let app = current_exe()?;
    Ok(if cfg!(target_os = "linux") { app.with_file_name("ferristube-sign-in") } else { app })
}

pub fn lacks_libraries(status: ExitStatus) -> bool {
    cfg!(target_os = "linux") && status.code() == Some(NOT_LOADED)
}

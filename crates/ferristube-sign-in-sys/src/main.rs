// So that the app itself starts without the libraries of the window. Elsewhere, the app shows the window by itself, and
// nobody needs this program.
#[cfg(target_os = "linux")]
fn main() {
    use ferristube_sign_in_page::{WindowRequest, run_window};
    use ferristube_sign_in_sys::sign_in;

    if let Some(request) = WindowRequest::read(std::env::args_os()) {
        run_window(request, sign_in);
    }
}

#[cfg(not(target_os = "linux"))]
fn main() {}

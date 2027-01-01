use gpui::{App, Application};

// Runs the app, and `end` once its windows are gone and everybody has heard of the exit.
pub fn run_until_end(app: Application, start: impl FnOnce(&mut App) + 'static, end: impl FnOnce() + 'static) {
    app.run(start);
    end();
    // The program ends either way, only later.
    #[cfg(windows)]
    let _ = crate::hurry_last_threads();
}

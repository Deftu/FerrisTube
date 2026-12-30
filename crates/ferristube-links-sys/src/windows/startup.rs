use std::path::Path;

use anyhow::{Context, Result};
use windows_registry::CURRENT_USER;

use super::Registry;

const NAME: &str = "FerrisTube";
const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
// What was switched off in the Task Manager or in Windows' settings.
const APPROVED: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run";

impl Registry {
    // Starts the program with this argument whenever the user signs in to Windows.
    pub fn start_at_sign_in(self, program: &Path, argument: &str) -> Result<()> {
        let command = command(program, argument)?;
        let run = CURRENT_USER.create(self.path(RUN)).context("starting with Windows")?;
        if run.get_string(NAME).is_ok_and(|known| known == command) {
            return Ok(());
        }
        run.set_string(NAME, &command).context("starting with Windows")
    }

    // Whoever switches it on here wants it, whatever they told Windows before.
    pub fn allow_start(self) -> Result<()> {
        self.remove_value(APPROVED)
    }

    // Leaves the entry of another copy of the program alone.
    pub fn stop_starting(self, program: &Path, argument: &str) -> Result<()> {
        let command = command(program, argument)?;
        let is_ours = CURRENT_USER.open(self.path(RUN)).and_then(|run| run.get_string(NAME));
        if is_ours.is_ok_and(|known| known == command) {
            self.remove_value(RUN)?;
            self.remove_value(APPROVED)?;
        }
        Ok(())
    }

    // Whether the user has switched it off in Windows itself.
    pub fn is_start_blocked(self) -> bool {
        let state = CURRENT_USER.open(self.path(APPROVED)).and_then(|approved| approved.get_value(NAME));
        // Odd numbers are the ones that are off.
        state.is_ok_and(|state| state.first().is_some_and(|first| first % 2 == 1))
    }

    fn remove_value(self, path: &str) -> Result<()> {
        if let Ok(key) = CURRENT_USER.options().read().write().open(self.path(path))
            && key.get_type(NAME).is_ok()
        {
            key.remove_value(NAME)?;
        }
        Ok(())
    }
}

fn command(program: &Path, argument: &str) -> Result<String> {
    let program = program.to_str().context("the program's path isn't text")?;
    Ok(format!("\"{program}\" {argument}"))
}

use std::env::home_dir;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};

pub const OPENER: &str = "open";

pub fn start_file() -> Result<PathBuf> {
    let home = home_dir().context("there is no home folder")?;
    Ok(home.join("Library/LaunchAgents/dev.deftu.FerrisTube.plist"))
}

// The system reads it at the next sign-in, and starts the program once.
pub fn entry(program: &Path, argument: &str) -> Result<String> {
    let program = program.to_str().context("the program's path isn't text")?;
    let program = program.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
    Ok(format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>Label</key>
    <string>dev.deftu.FerrisTube</string>
    <key>ProgramArguments</key>
    <array>
        <string>{program}</string>
        <string>{argument}</string>
    </array>
    <key>RunAtLoad</key>
    <true/>
</dict>
</plist>
"#
    ))
}

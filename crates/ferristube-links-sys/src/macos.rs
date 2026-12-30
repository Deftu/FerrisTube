use std::env::home_dir;
use std::fs::read_dir;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use objc2_app_kit::NSWorkspace;
use objc2_foundation::{NSString, NSURL};

use crate::{Engine, Programs};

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

// The default first, and then what is in the folders for apps.
pub fn programs() -> Programs {
    let own = home_dir().map(|home| home.join("Applications"));
    let folders = [Some(PathBuf::from("/Applications")), own].into_iter().flatten();
    let entries = folders.filter_map(|folder| read_dir(folder).ok()).flatten().flatten().map(|entry| entry.path());
    let mut apps: Vec<_> = entries.filter(|path| is_app(path) && Engine::of(path).is_some()).collect();
    apps.sort();
    Programs::sort(default_app().map(named), apps.into_iter().map(named))
}

fn is_app(path: &Path) -> bool {
    path.extension().is_some_and(|kind| kind == "app")
}

fn named(path: PathBuf) -> (String, Option<PathBuf>) {
    let name = path.file_stem().unwrap_or_default().to_string_lossy().into_owned();
    (name, Some(path))
}

fn default_app() -> Option<PathBuf> {
    let link = NSURL::URLWithString(&NSString::from_str("https://example.com/"))?;
    let app = NSWorkspace::sharedWorkspace().URLForApplicationToOpenURL(&link)?;
    Some(PathBuf::from(app.path()?.to_string()))
}

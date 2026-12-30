use std::env::home_dir;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use objc2_app_kit::NSWorkspace;
use objc2_foundation::{NSString, NSURL};

use crate::Programs;
use crate::engine::engine;
use crate::program::Candidate;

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

// All apps that open web links, wherever they are.
pub fn programs() -> Programs {
    let Some(link) = NSURL::URLWithString(&NSString::from_str("https://example.com/")) else {
        return Programs::default();
    };
    let workspace = NSWorkspace::sharedWorkspace();
    let path = |app: &NSURL| Some(PathBuf::from(app.path()?.to_string()));
    let default = workspace.URLForApplicationToOpenURL(&link).and_then(|app| path(&app));
    let all = workspace.URLsForApplicationsToOpenURL(&link);
    let mut others: Vec<_> = all.iter().filter_map(|app| path(&app)).filter(|app| !is_in_trash(app)).collect();
    others.sort();
    Programs::sort(default.map(candidate), others.into_iter().map(candidate))
}

fn is_in_trash(app: &Path) -> bool {
    app.components().any(|part| part.as_os_str() == ".Trash")
}

fn candidate(path: PathBuf) -> Candidate {
    let name = path.file_stem().unwrap_or_default().to_string_lossy().into_owned();
    Candidate { name, engine: engine(&path), path, flatpak: Vec::new() }
}

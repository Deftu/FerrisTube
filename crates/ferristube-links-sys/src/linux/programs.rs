use std::env::{split_paths, var_os};
use std::fs::{read_dir, read_to_string};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::thread::spawn;

use anyhow::{Context, Result, bail, ensure};
use url::Url;

use super::entry::{command, value};
use super::folder;
use crate::{Browser, Launch};

const USUAL_FOLDERS: &str = "/usr/local/share:/usr/share";
const HTTPS: &str = "x-scheme-handler/https";

// Where desktop files are. Earlier ones win over later ones with the same name.
fn folders() -> Vec<PathBuf> {
    let shared = var_os("XDG_DATA_DIRS").filter(|folders| !folders.is_empty()).unwrap_or_else(|| USUAL_FOLDERS.into());
    let shared = split_paths(&shared).filter(|folder| folder.is_absolute());
    let own = folder("XDG_DATA_HOME", ".local/share").ok();
    own.into_iter().chain(shared).map(|folder| folder.join("applications")).collect()
}

// The program with this desktop file, if it opens web links.
pub fn browser(id: &str) -> Option<Browser> {
    let file = folders().into_iter().map(|folder| folder.join(id)).find(|file| file.is_file())?;
    read(id, &file)
}

fn read(id: &str, file: &Path) -> Option<Browser> {
    let text = read_to_string(file).ok()?;
    let is_browser = value(&text, "MimeType")?.split(';').any(|kind| kind.trim() == HTTPS);
    let is_gone = value(&text, "Hidden") == Some("true");
    if !is_browser || is_gone {
        return None;
    }
    let name = value(&text, "Name")?.to_owned();
    Some(Browser { id: id.to_owned(), name, launch: Launch::Command(value(&text, "Exec")?.to_owned()) })
}

pub fn browsers(is_own: impl Fn(&str) -> bool) -> Vec<Browser> {
    let mut seen = Vec::new();
    let mut browsers = Vec::new();
    for entry in folders().iter().filter_map(|folder| read_dir(folder).ok()).flatten().flatten() {
        let Ok(id) = entry.file_name().into_string() else { continue };
        if !id.ends_with(".desktop") || is_own(&id) || seen.contains(&id) {
            continue;
        }
        browsers.extend(read(&id, &entry.path()));
        seen.push(id);
    }
    browsers.sort_by_key(|browser| browser.name.to_lowercase());
    browsers
}

pub fn start(browser: &Browser, link: &Url) -> Result<()> {
    let Launch::Command(exec) = &browser.launch else { bail!("not a program") };
    let words = command(exec, link.as_str()).with_context(|| format!("can't be started: {exec}"))?;
    let (program, arguments) = words.split_first().context("no program")?;
    let mut program = Command::new(program);
    program.args(arguments).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    let mut started = program.spawn().context("starting it")?;
    // It has to be waited for, or it stays in the list of programs.
    spawn(move || started.wait());
    Ok(())
}

// What the desktop's own tool answers.
pub fn ask(tool: &str, arguments: &[&str]) -> Result<String> {
    let answer = Command::new(tool).args(arguments).stdin(Stdio::null()).output();
    let answer = answer.with_context(|| format!("starting {tool}"))?;
    ensure!(answer.status.success(), "{tool}: {}", String::from_utf8_lossy(&answer.stderr).trim());
    Ok(String::from_utf8_lossy(&answer.stdout).trim().to_owned())
}

use std::env::{split_paths, var_os};
use std::fs::{read_dir, read_to_string};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::thread::spawn;

use anyhow::{Context, Result, bail, ensure};
use url::Url;

use super::entry::{command, value};
use super::{folder, wrapper};
use crate::engine::{self, Found};
use crate::program::Candidate;
use crate::{Browser, Launch};

const USUAL_FOLDERS: &str = "/usr/local/share:/usr/share";
const HTTPS: &str = "x-scheme-handler/https";
const SHARED_FLATPAKS: &str = "/var/lib/flatpak";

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

// How it can be started on a folder of the app's own.
pub fn program(browser: Browser) -> Candidate {
    let Browser { name, launch, .. } = browser;
    let words = if let Launch::Command(exec) = &launch { command(exec, "") } else { None }.unwrap_or_default();
    // It can start with variables for the browser.
    let is_before = |word: &&String| *word == "env" || word.ends_with("/env") || word.contains('=');
    let words: Vec<_> = words.into_iter().skip_while(|word| is_before(&word)).collect();
    let refuse = |path: &str, reason| Candidate {
        name: name.clone(),
        path: path.into(),
        flatpak: Vec::new(),
        engine: Err(reason),
    };
    let Some((first, arguments)) = words.split_first() else { return refuse("", "its desktop file can't be read") };
    let Some(path) = on_path(first) else { return refuse(first, "not there") };
    if is_called(&path, "flatpak") {
        let Some(flatpak) = flatpak_run(arguments) else { return refuse(first, "starts no Flatpak") };
        let engine = flatpak_engine(flatpak.last().map_or("", |id| id));
        return Candidate { name, path, flatpak, engine };
    }
    let engine = wrapper::engine(&path);
    Candidate { name, path, flatpak: Vec::new(), engine }
}

// Up to the package's name. The rest is for links, and so is the option that takes files from them.
fn flatpak_run(arguments: &[String]) -> Option<Vec<String>> {
    let run = arguments.iter().position(|word| word == "run")?;
    let id = run + 1 + arguments[run + 1..].iter().position(|word| !word.starts_with('-'))?;
    Some(arguments[run..=id].iter().filter(|word| *word != "--file-forwarding").cloned().collect())
}

fn flatpak_engine(id: &str) -> Found {
    // Each installation brings its desktop files in a folder of its own.
    let brought = folders().into_iter().filter_map(|folder| Some(folder.parent()?.parent()?.parent()?.to_owned()));
    let own = folder("XDG_DATA_HOME", ".local/share").ok().map(|folder| folder.join("flatpak"));
    let installations = brought.chain(own).chain([SHARED_FLATPAKS.into()]);
    let mut files = installations.map(|root| root.join("app").join(id).join("current/active/files"));
    let Some(files) = files.find(|files| files.is_dir()) else { return Err("its files can't be found") };
    let nested = ["lib", "opt"].into_iter().flat_map(|folder| engine::folders(&files.join(folder)));
    let mut places = engine::folders(&files).into_iter().chain(nested);
    places.find_map(|place| engine::in_folder(&place)).unwrap_or(Err(engine::OTHER))
}

// A name without a folder is looked for as a shell does.
pub fn on_path(name: &str) -> Option<PathBuf> {
    if name.contains('/') {
        return Some(PathBuf::from(name)).filter(|path| path.is_absolute() && path.is_file());
    }
    split_paths(&var_os("PATH")?).map(|folder| folder.join(name)).find(|path| path.is_file())
}

pub fn is_called(path: &Path, name: &str) -> bool {
    path.file_name().is_some_and(|found| found == name)
}

// What the desktop's own tool answers.
pub fn ask(tool: &str, arguments: &[&str]) -> Result<String> {
    let answer = Command::new(tool).args(arguments).stdin(Stdio::null()).output();
    let answer = answer.with_context(|| format!("starting {tool}"))?;
    ensure!(answer.status.success(), "{tool}: {}", String::from_utf8_lossy(&answer.stderr).trim());
    Ok(String::from_utf8_lossy(&answer.stdout).trim().to_owned())
}

use std::env::current_exe;
use std::os::windows::process::CommandExt;
use std::path::PathBuf;
use std::process::{Command, Stdio};

use anyhow::{Context, Result, ensure};
use url::Url;
use windows::Win32::System::Environment::GetCommandLineW;
use windows::Win32::UI::Shell::SHEvaluateSystemCommandTemplate;
use windows::core::{HSTRING, PWSTR};

use super::association::activate;
use super::com::take;
use super::is_same;
use crate::engine::engine;
use crate::program::Candidate;
use crate::{Browser, LINK_FLAG, Launch};

// What Windows keeps of them can't be started directly.
const FROM_STORE: &str = "from the Microsoft Store";
const PLACEHOLDERS: [&str; 4] = ["\"%1\"", "%1", "\"%L\"", "%L"];

// Windows puts a link into the command line as it is. Split up as usual, one with quotes in it would become
// several arguments, and could pass for other options.
pub fn link_argument() -> Option<String> {
    // SAFETY: the command line lives as long as the program.
    let line = unsafe { String::from_utf16_lossy(GetCommandLineW().as_wide()) };
    let arguments = match line.strip_prefix('"') {
        Some(line) => line.split_once('"')?.1,
        None => line.split_once(char::is_whitespace)?.1,
    };
    let link = arguments.trim_start().strip_prefix(LINK_FLAG)?;
    if !link.starts_with(char::is_whitespace) {
        return None;
    }
    let link = link.trim();
    let link = link.strip_prefix('"').unwrap_or(link);
    Some(link.strip_suffix('"').unwrap_or(link).to_owned())
}

pub fn start(browser: &Browser, link: &Url) -> Result<()> {
    let link = link.as_str();
    let command = match &browser.launch {
        Launch::App(app) => return activate(app, link),
        Launch::Command(command) => command,
    };
    let (program, arguments) = split(command)?;
    // Rust runs batch files in a shell.
    ensure!(program.extension().is_some_and(|kind| kind.eq_ignore_ascii_case("exe")), "not a program: {command}");
    ensure!(!is_same(&program, &current_exe()?), "the browser is FerrisTube itself");
    // A parsed link has no spaces and no quotes, so it stays one argument.
    let arguments = match PLACEHOLDERS.into_iter().find(|placeholder| arguments.contains(placeholder)) {
        Some(placeholder) => arguments.replacen(placeholder, link, 1),
        None => format!("{arguments} {link}"),
    };
    let mut command = Command::new(&program);
    command.raw_arg(arguments).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    command.spawn().with_context(|| format!("starting {}", program.display()))?;
    Ok(())
}

// How it can be started on a folder of the app's own.
pub fn program(browser: Browser) -> Candidate {
    let Browser { name, launch, .. } = browser;
    let (path, engine) = match launch {
        Launch::App(app) => (app.into(), Err(FROM_STORE)),
        Launch::Command(command) => match split(&command) {
            Err(_) => (command.into(), Err("its command can't be read")),
            Ok((path, _)) => {
                let engine = if path.components().any(|part| part.as_os_str().eq_ignore_ascii_case("WindowsApps")) {
                    Err(FROM_STORE)
                } else if path.is_file() {
                    engine(&path)
                } else {
                    Err("not there")
                };
                (path, engine)
            }
        },
    };
    Candidate { name, path, flatpak: Vec::new(), engine }
}

fn split(command: &str) -> Result<(PathBuf, String)> {
    let (mut program, mut arguments) = (PWSTR::null(), PWSTR::null());
    // SAFETY: the pointers outlive the call, and the strings are ours to free.
    unsafe {
        SHEvaluateSystemCommandTemplate(&HSTRING::from(command), &mut program, None, Some(&mut arguments))
            .with_context(|| format!("can't be started: {command}"))?;
        let (program, arguments) = (take(program), take(arguments));
        Ok((program.context("no program")?.into(), arguments.unwrap_or_default()))
    }
}

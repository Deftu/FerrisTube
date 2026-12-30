use std::fs::{File, canonicalize};
use std::io::Read;
use std::path::Path;

use super::programs::{is_called, on_path};
use crate::engine::{Found, OTHER, beside, by_name};

const SNAP: &str = "a Snap, which can't see FerrisTube's folder";
const SANDBOXED: &str = "runs in a sandbox that can't see FerrisTube's folder";
const SANDBOXES: [&str; 2] = ["firejail", "flatpak"];
const SNAPS: &str = "/snap/";
const LONGEST_SCRIPT: u64 = 64 << 10;
// Scripts can start other scripts.
const MOST_STEPS: u32 = 5;
// They hand on what they were given with one of these.
const ARGUMENTS: [&str; 3] = ["$@", "${@", "$*"];

pub fn engine(program: &Path) -> Found {
    look(program, MOST_STEPS).unwrap_or_else(|| by_name(program).ok_or(OTHER))
}

// Nothing if neither the program's folder nor what it starts tells.
fn look(program: &Path, steps: u32) -> Option<Found> {
    let target = canonicalize(program).ok()?;
    if is_called(&target, "snap") || [program, &target].iter().any(|path| path.starts_with("/snap")) {
        return Some(Err(SNAP));
    }
    if SANDBOXES.iter().any(|sandbox| is_called(&target, sandbox)) {
        return Some(Err(SANDBOXED));
    }
    if let Some(found) = beside(&target) {
        return Some(found);
    }
    let script = script(&target)?;
    // Ubuntu puts such a script in the usual place.
    if script.contains(SNAPS) {
        return Some(Err(SNAP));
    }
    let steps = steps.checked_sub(1)?;
    started(&script).iter().filter_map(|name| on_path(name)).find_map(|path| look(&path, steps))
}

fn script(path: &Path) -> Option<String> {
    let mut start = Vec::new();
    File::open(path).ok()?.take(LONGEST_SCRIPT).read_to_end(&mut start).ok()?;
    start.starts_with(b"#!").then(|| String::from_utf8_lossy(&start).into_owned())
}

// The programs that a script hands its arguments to. It isn't run, so only plain variables are known.
fn started(script: &str) -> Vec<String> {
    let script = script.replace("\\\n", " ");
    let mut variables: Vec<(&str, String)> = Vec::new();
    let mut programs = Vec::new();
    for line in script.lines().map(str::trim).filter(|line| !line.starts_with('#')) {
        if ARGUMENTS.iter().any(|arguments| line.contains(arguments)) {
            let command = line.rsplit_once("exec ").map_or(line, |(_, command)| command);
            programs.extend(program(&filled(command, &variables)));
        } else if let Some((name, value)) = line.strip_prefix("export ").unwrap_or(line).split_once('=')
            && name.chars().all(|letter| letter.is_ascii_alphanumeric() || letter == '_')
            && variables.iter().all(|(known, _)| *known != name)
        {
            let value = words(&filled(value, &variables)).into_iter().next().unwrap_or_default();
            variables.push((name, value));
        }
    }
    programs
}

fn filled(text: &str, variables: &[(&str, String)]) -> String {
    let mut text = text.to_owned();
    // The longest first, because one name can be the start of another.
    let mut variables: Vec<_> = variables.iter().collect();
    variables.sort_by_key(|(name, _)| usize::MAX - name.len());
    for (name, value) in variables {
        text = text.replace(&format!("${{{name}}}"), value).replace(&format!("${name}"), value);
    }
    text
}

fn program(command: &str) -> Option<String> {
    let mut words = words(command).into_iter();
    loop {
        let word = words.next()?;
        match &*word {
            // The name that the program sees.
            "-a" => drop(words.next()),
            "env" | "/usr/bin/env" => {}
            _ if word.contains('=') || word.starts_with('-') => {}
            _ => return Some(word),
        }
    }
}

fn words(text: &str) -> Vec<String> {
    let mut words = vec![String::new()];
    let mut quote = None;
    for letter in text.chars() {
        match quote {
            Some(end) if letter == end => quote = None,
            None if matches!(letter, '"' | '\'') => quote = Some(letter),
            None if letter.is_whitespace() => words.push(String::new()),
            _ => words.last_mut().expect("there is always one").push(letter),
        }
    }
    words.retain(|word| !word.is_empty());
    words
}

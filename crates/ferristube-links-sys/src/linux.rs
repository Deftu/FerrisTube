mod entry;
mod programs;
mod registry;
mod sandbox;
mod wrapper;

use std::env::{args_os, home_dir, var_os};
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};

use crate::LINK_FLAG;

use self::entry::quoted;
pub use self::registry::Registry;

pub const OPENER: &str = "xdg-open";

pub fn start_file() -> Result<PathBuf> {
    Ok(folder("XDG_CONFIG_HOME", ".config")?.join("autostart/dev.deftu.FerrisTube.desktop"))
}

// What the desktop reads at sign-in.
pub fn entry(program: &Path, argument: &str) -> Result<String> {
    Ok(format!("[Desktop Entry]\nType=Application\nName=FerrisTube\nExec={} {argument}\n", quoted(program)?))
}

// The person's own, unless they moved it. A relative path has to be ignored.
fn folder(variable: &str, usual: &str) -> Result<PathBuf> {
    let moved = var_os(variable).map(PathBuf::from).filter(|folder| folder.is_absolute());
    moved.or_else(|| Some(home_dir()?.join(usual))).context("there is no home folder")
}

// The desktop starts the program with the link as an argument of its own, whatever is in it.
pub fn link_argument() -> Option<String> {
    let mut arguments = args_os().skip(1);
    if arguments.next()? != *LINK_FLAG {
        return None;
    }
    arguments.next()?.into_string().ok()
}

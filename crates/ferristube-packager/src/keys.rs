use std::env::var;
use std::fs::read_to_string;
use std::path::Path;

use anyhow::{Context, Result, ensure};
use minisign_verify::PublicKey;

const CRATE: &str = "crates/ferristube-update";
const KEYS: [&str; 2] = ["keys/a.pub", "keys/b.pub"];

// A released app without the keys could never be updated, and nobody would notice. Other builds do without.
pub fn check(repository: &Path) -> Result<()> {
    if is_release() { check_all(&repository.join(CRATE)) } else { Ok(()) }
}

pub fn is_release() -> bool {
    var("GITHUB_REF_TYPE").is_ok_and(|kind| kind == "tag")
}

fn check_all(folder: &Path) -> Result<()> {
    let mut known = Vec::new();
    for name in KEYS {
        let text = read_to_string(folder.join(name)).with_context(|| format!("a release needs {CRATE}/{name}"))?;
        let key = PublicKey::decode(&text).with_context(|| format!("{name} isn't a public key of minisign"))?;
        ensure!(!known.contains(&key), "both keys are the same, so there's no spare one");
        known.push(key);
    }
    let source = read_to_string(folder.join("src/source.rs")).context("reading which keys the app knows")?;
    for name in KEYS {
        ensure!(source.contains(&format!("include_str!(\"../{name}\")")), "the app doesn't use {name}");
    }
    Ok(())
}

use std::env::{var, var_os};
use std::path::Path;

use anyhow::{Context, Result};

fn main() -> Result<()> {
    println!("cargo:rerun-if-changed=l10n");
    let out = var("OUT_DIR").context("cargo names the folder")?;
    ferristube_text_build::build(Path::new("l10n"), Path::new(&out), var_os("CARGO_FEATURE_MADE_UP").is_some())
}

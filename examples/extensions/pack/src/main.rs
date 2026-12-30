use std::env::{args_os, var_os};
use std::ffi::OsString;
use std::fs::{File, metadata, read, read_dir};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use anyhow::{Context, Result, bail, ensure};
use serde_json::{Value, from_slice};
use wit_component::ComponentEncoder;
use zip::ZipWriter;
use zip::write::SimpleFileOptions;

const HELP: &str = "\
Builds the FerrisTube extension in this folder and packs it into one .ferristube file.

    ferristube-pack                builds the Rust code first
    ferristube-pack --code FILE    packs a .wasm file that something else has built

It takes manifest.json, icon.png and licenses from the folder \"package\".";

const FOLDER: &str = "package";
const TARGET: &str = "wasm32-unknown-unknown";
// How a component begins. A plain module has another version in the same place.
const COMPONENT: [u8; 8] = *b"\0asm\x0d\0\x01\0";

fn main() -> Result<()> {
    let arguments: Vec<OsString> = args_os().skip(1).collect();
    let code = match &*arguments {
        [] => None,
        [flag, file] if flag == "--code" => Some(PathBuf::from(file)),
        _ => {
            println!("{HELP}");
            return Ok(());
        }
    };

    let folder = Path::new(FOLDER);
    let manifest = read(folder.join("manifest.json")).context("There is no package/manifest.json in this folder")?;
    let known: Value = from_slice(&manifest).context("package/manifest.json isn't valid JSON")?;
    let id = known["id"].as_str().context("package/manifest.json has no \"id\"")?;
    let icon = read(folder.join("icon.png")).context("There is no package/icon.png")?;

    let code = match code {
        Some(code) => code,
        None => build()?,
    };
    let code = component(&code)?;

    let path = PathBuf::from(format!("{id}.ferristube"));
    let mut package = ZipWriter::new(File::create(&path).with_context(|| format!("Creating {}", path.display()))?);
    let mut add = |name: &str, data: &[u8]| -> Result<()> {
        package.start_file(name, SimpleFileOptions::default())?;
        Ok(package.write_all(data)?)
    };
    add("manifest.json", &manifest)?;
    add("code.wasm", &code)?;
    add("icon.png", &icon)?;
    for license in read_dir(folder.join("licenses")).context("There is no package/licenses folder")? {
        let license = license?;
        let name = license.file_name();
        add(&format!("licenses/{}", name.to_string_lossy()), &read(license.path())?)?;
    }
    package.finish()?;

    let size = metadata(&path)?.len();
    println!("{} is ready: {} KB, with {} KB of code", path.display(), size.div_ceil(1024), code.len().div_ceil(1024));
    Ok(())
}

// Returns where Cargo has put the code.
fn build() -> Result<PathBuf> {
    ensure!(Path::new("Cargo.toml").exists(), "There is no Cargo.toml in this folder. For other languages, use --code");
    let cargo = var_os("CARGO").unwrap_or_else(|| "cargo".into());
    let output = Command::new(cargo)
        .args(["build", "--release", "--target", TARGET, "--message-format", "json-render-diagnostics"])
        .stderr(Stdio::inherit())
        .output()
        .context("Starting Cargo")?;
    ensure!(output.status.success(), "The code doesn't build. Cargo says why above");
    let lines = output.stdout.split(|byte| *byte == b'\n').filter_map(|line| from_slice::<Value>(line).ok());
    let files = lines.flat_map(|line| line["filenames"].as_array().cloned().unwrap_or_default());
    let mut code = files
        .filter_map(|file| Some(PathBuf::from(file.as_str()?)))
        .filter(|file| file.extension().is_some_and(|extension| extension == "wasm"));
    code.next_back().context("Cargo built no .wasm file. Cargo.toml needs crate-type = [\"cdylib\"] under [lib]")
}

fn component(path: &Path) -> Result<Vec<u8>> {
    let code = read(path).with_context(|| format!("Reading {}", path.display()))?;
    if code.starts_with(&COMPONENT) {
        return Ok(code);
    }
    if !code.starts_with(b"\0asm") {
        bail!("{} isn't WebAssembly", path.display());
    }
    let component = ComponentEncoder::default().validate(true).module(&code).and_then(|encoder| encoder.encode());
    component.with_context(|| format!("{} can't be made into a component", path.display()))
}

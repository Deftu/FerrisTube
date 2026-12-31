use std::env::var_os;
use std::fs::copy;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};

const SOURCE: &str = "src/windows/watch.hlsl";
// Each is the name of a function in there.
const SHADERS: [&str; 2] = ["compare", "cut"];

// Goes by the same variables as the renderer of the window: GPUI_FXC_PATH names Windows' compiler, and GPUI_SHADERS_DIR
// a folder with shaders that are compiled already, for a build on another system.
fn main() -> Result<()> {
    println!("cargo::rerun-if-changed=build.rs");
    println!("cargo::rerun-if-changed={SOURCE}");
    println!("cargo::rerun-if-env-changed=GPUI_FXC_PATH");
    println!("cargo::rerun-if-env-changed=GPUI_SHADERS_DIR");
    if var_os("CARGO_CFG_TARGET_OS").is_none_or(|system| system != "windows") {
        return Ok(());
    }
    let out = PathBuf::from(var_os("OUT_DIR").context("only Cargo can run this")?);
    match var_os("GPUI_SHADERS_DIR") {
        Some(folder) => take_compiled(Path::new(&folder), &out),
        None => compile(&out),
    }
}

fn take_compiled(folder: &Path, out: &Path) -> Result<()> {
    println!("cargo::rerun-if-changed={}", folder.display());
    for shader in SHADERS {
        let name = file_name(shader);
        let from = folder.join(&name);
        copy(&from, out.join(name)).with_context(|| format!("copying {}", from.display()))?;
    }
    Ok(())
}

fn file_name(shader: &str) -> String {
    format!("watch_{shader}.cso")
}

#[cfg(windows)]
fn compile(out: &Path) -> Result<()> {
    use std::process::Command;

    use anyhow::ensure;

    let compiler = compiler()?;
    for shader in SHADERS {
        // Without optimization, the graphics card would pay for it in every frame.
        let output = Command::new(&compiler)
            .args(["/nologo", "/O3", "/T", "cs_5_0", "/E", shader, "/Fo"])
            .arg(out.join(file_name(shader)))
            .arg(SOURCE)
            .output()
            .with_context(|| format!("running {}", compiler.display()))?;
        ensure!(output.status.success(), "compiling {shader}: {}", String::from_utf8_lossy(&output.stderr));
    }
    Ok(())
}

#[cfg(windows)]
fn compiler() -> Result<PathBuf> {
    use find_msvc_tools::find_windows_sdk;

    if let Some(compiler) = var_os("GPUI_FXC_PATH").map(PathBuf::from).filter(|compiler| compiler.exists()) {
        return Ok(compiler);
    }
    let system = var_os("CARGO_CFG_TARGET_ARCH").context("only Cargo can run this")?;
    let sdk = find_windows_sdk(&system.to_string_lossy()).context("the Windows SDK isn't installed")?;
    let mut compilers = sdk.path().map(|folder| folder.join("fxc.exe"));
    compilers.find(|compiler| compiler.is_file()).context("the Windows SDK has no fxc.exe. GPUI_FXC_PATH can name it")
}

// Enough to check the code. A program that is built this way can't watch the picture.
#[cfg(not(windows))]
fn compile(out: &Path) -> Result<()> {
    use std::fs::write;

    use anyhow::ensure;

    let is_debug = var_os("CARGO_CFG_DEBUG_ASSERTIONS").is_some();
    ensure!(is_debug, "shaders are only compiled on Windows. GPUI_SHADERS_DIR has to name a folder with finished ones");
    SHADERS.iter().try_for_each(|shader| write(out.join(file_name(shader)), [])).context("writing empty shaders")
}

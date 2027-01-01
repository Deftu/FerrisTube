use std::path::Path;

use anyhow::Result;
#[cfg(windows)]
use winresource::WindowsResource;

// What Windows shows about a program under "Details".
#[cfg(windows)]
fn add_names(resource: &mut WindowsResource, description: &str) {
    resource
        .set("ProductName", "FerrisTube")
        .set("FileDescription", description)
        .set("CompanyName", "Deftu")
        .set("LegalCopyright", "Copyright Deftu and contributors, GPL-3.0-only");
}

// For the app's build script. Only Windows keeps these inside the executable.
#[cfg(windows)]
pub fn describe_app(name: &str, icons: &[&str]) -> Result<()> {
    use anyhow::Context;

    use crate::ffmpeg::is_for_windows;

    if !is_for_windows() {
        return Ok(());
    }
    let mut resource = WindowsResource::new();
    // They are numbered from 1. GPUI uses the first one for its windows, and Windows for the file.
    for (index, icon) in icons.iter().enumerate() {
        println!("cargo::rerun-if-changed={icon}");
        resource.set_icon_with_id(icon, &(index + 1).to_string());
    }
    add_names(&mut resource, name);
    resource.compile().context("adding the icon to the app")
}

#[cfg(not(windows))]
pub fn describe_app(_: &str, _: &[&str]) -> Result<()> {
    Ok(())
}

// For the setup's build script, which gets its manifest from GPUI. `contents` has the files that the setup carries, as
// `files.json` and `files.xz`. It finds them again by the numbers that they get here.
#[cfg(windows)]
pub fn describe_setup(icon: &str, contents: Option<&Path>) -> Result<()> {
    use anyhow::Context;

    use crate::ffmpeg::is_for_windows;

    if !is_for_windows() {
        return Ok(());
    }
    // Otherwise a file with the name of one of Windows' libraries, in the folder for downloads, would run as a part of this.
    println!("cargo::rustc-link-arg-bins=/DEPENDENTLOADFLAG:0x800");
    println!("cargo::rerun-if-changed={icon}");
    let mut resource = WindowsResource::new();
    add_names(&mut resource, "FerrisTube Setup");
    resource.set_icon(icon);
    resource.set("OriginalFilename", "ferristube-setup.exe");
    for (number, name) in [(1, "files.json"), (2, "files.xz")] {
        let Some(contents) = contents else { break };
        let file = contents.join(name);
        println!("cargo::rerun-if-changed={}", file.display());
        // The resource compiler takes a backslash for the beginning of a special character.
        let path = file.to_str().context("the folder's name isn't text")?.replace('\\', "/");
        resource.append_rc_content(&format!("{number} RCDATA \"{path}\"\n"));
    }
    resource.compile().context("adding the icon and the files to the setup")
}

#[cfg(not(windows))]
pub fn describe_setup(_: &str, _: Option<&Path>) -> Result<()> {
    Ok(())
}

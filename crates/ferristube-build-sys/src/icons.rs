use anyhow::Result;

// For the app's build script. Only Windows keeps these inside the executable.
#[cfg(windows)]
pub fn describe_app(name: &str, icons: &[&str]) -> Result<()> {
    use anyhow::Context;
    use winresource::WindowsResource;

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
    resource.set("ProductName", name).set("FileDescription", name);
    resource.compile().context("adding the icon to the app")
}

#[cfg(not(windows))]
pub fn describe_app(_: &str, _: &[&str]) -> Result<()> {
    Ok(())
}

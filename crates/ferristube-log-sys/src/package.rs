use std::env::{current_exe, var_os};
use std::fs::read_to_string;
use std::path::Path;

// What the packager puts beside the program, or into the resources of a Mac's bundle.
const MARKERS: [&str; 2] = ["package", "../Resources/package"];

// What this copy of the app came in.
pub fn package() -> String {
    if cfg!(target_os = "android") {
        return "apk".into();
    }
    if cfg!(target_os = "ios") {
        return "ipa".into();
    }
    if Path::new("/.flatpak-info").exists() {
        return "flatpak".into();
    }
    let program = current_exe().unwrap_or_default();
    // Another AppImage hands its own down to the programs that it starts.
    if var_os("APPDIR").is_some_and(|folder| program.starts_with(folder)) {
        return "appimage".into();
    }
    let folder = program.parent().unwrap_or(Path::new(""));
    let marker = MARKERS.iter().find_map(|marker| read_to_string(folder.join(marker)).ok());
    marker.map_or_else(|| "own build".into(), |marker| marker.trim().to_owned())
}

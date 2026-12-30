use std::process::Command;

// The desktop's own switch. GNOME keeps it in its settings, and so do the desktops that are based on it. Others have
// none that all programs can read, so it's on there.
pub fn are_animations_on() -> bool {
    let asked = Command::new("gsettings").args(["get", "org.gnome.desktop.interface", "enable-animations"]).output();
    !asked.is_ok_and(|asked| asked.stdout.starts_with(b"false"))
}

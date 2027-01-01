// Which package the running program came from, and so which one replaces it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    WindowsSetup,
    WindowsZip,
    LinuxAppImage,
    LinuxTar,
    MacArm64,
    AndroidArm64,
}

impl Kind {
    // Its name in the list of a release.
    pub fn key(self) -> &'static str {
        match self {
            Self::WindowsSetup => "windows-setup",
            Self::WindowsZip => "windows-zip",
            Self::LinuxAppImage => "linux-appimage",
            Self::LinuxTar => "linux-tar",
            Self::MacArm64 => "mac-arm64",
            Self::AndroidArm64 => "android-arm64",
        }
    }
}

// What the app can do on it. Whatever it can't isn't offered.
#[derive(Clone, Copy, Debug)]
pub struct System {
    pub is_windows: bool,
    // Its keys for commands: Command on a Mac, and Control everywhere else.
    pub has_command_key: bool,
    // One at the top of the screen, for the program in front.
    pub has_menu_bar: bool,
    pub has_glow: bool,
    pub has_hdr: bool,
    // Whether a video that goes all around the person can be drawn as they see it. Without that, it plays flat.
    pub has_spheres: bool,
    pub animates_full_screen: bool,
    // Whether a window can become smaller than it was allowed to be when it opened.
    pub reshapes_windows: bool,
    pub changes_icons: bool,
    // Whether what is behind a window can show through it. Not every desktop does it: `Window::can_show_backdrop`.
    pub sees_through: bool,
}

impl System {
    // Texts that name Windows need other words elsewhere.
    pub const fn words(&self, on_windows: &'static str, elsewhere: &'static str) -> &'static str {
        if self.is_windows { on_windows } else { elsewhere }
    }
}

// An icon of the app: its number inside of the executable, where 1 is the app's own, and the same as a PNG.
#[derive(Clone, Copy, Debug)]
pub struct ProgramIcon {
    pub number: u16,
    pub picture: &'static [u8],
}

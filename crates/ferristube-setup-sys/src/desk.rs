// What the person has set in the system that a window should follow.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Desk {
    // 1 is the usual size.
    pub text_scale: f32,
    pub is_dark: bool,
    pub has_motion: bool,
    pub is_right_to_left: bool,
    pub contrast: Option<Contrast>,
}

// The colours of a contrast theme, as 0xRRGGBB.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Contrast {
    pub background: u32,
    pub text: u32,
    pub quiet_text: u32,
    pub button: u32,
    pub button_text: u32,
    pub chosen: u32,
    pub chosen_text: u32,
    pub link: u32,
}

impl Default for Desk {
    fn default() -> Self {
        Self { text_scale: 1.0, is_dark: false, has_motion: true, is_right_to_left: false, contrast: None }
    }
}

// How the picture is changed while it's drawn. 1 changes nothing for the first three, and 0 for the last.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Filter {
    pub brightness: f32,
    pub contrast: f32,
    pub saturation: f32,
    pub sharpness: f32,
}

impl Default for Filter {
    fn default() -> Self {
        Self { brightness: 1.0, contrast: 1.0, saturation: 1.0, sharpness: 0.0 }
    }
}

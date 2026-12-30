mod options;

use ferristube_extension::{Extension, Info, Kind, OptionInfo};

pub use options::Ambient;

pub static INFO: Info = Info {
    id: "ambient-light",
    name: "Ambient Light",
    description: "The colors at the edges of a video glow onto the page around it. Press G on a video to turn it on or off.",
    credit: Some(("Ambient light for YouTube", "https://github.com/WesselKroos/youtube-ambilight")),
    license: None,
    is_on_by_default: false,
    options: &[
        heading("glow", "Glow", None),
        percent("spread", "Spread", "How far the glow reaches around the video.", 0.0, 400.0, 17.0),
        percent("blur", "Blur", "How soft the glow is.", 0.0, 100.0, 30.0),
        percent("edge", "Edge size", "How much of the video's edge the glow is made of.", 1.0, 60.0, 12.0),
        percent(
            "fade-start",
            "Fade start",
            "Where the glow starts to fade. 0% is at the video, 100% is where the glow ends.",
            -50.0,
            100.0,
            15.0,
        ),
        percent(
            "fade-curve",
            "Fade curve",
            "A low number keeps the glow bright for longer. A high one fades it sooner.",
            1.0,
            100.0,
            35.0,
        ),
        heading("colors", "Colors", None),
        percent("brightness", "Brightness", "", 0.0, 200.0, 100.0),
        percent("contrast", "Contrast", "", 0.0, 200.0, 100.0),
        percent("saturation", "Saturation", "", 0.0, 200.0, 100.0),
        heading("changes", "Smooth changes", None),
        OptionInfo {
            id: "fade-time",
            name: "Fade time",
            description: Some("How long the glow takes to follow a change in the video."),
            kind: Kind::Number { min: 0.0, max: 15.0, step: 0.1, unit: "s", default: 0.0 },
        },
        heading("bars", "Black bars", None),
        OptionInfo {
            id: "fill-bars",
            name: "Replace black bars",
            description: Some("If a video has black bars in its picture, the glow covers them."),
            kind: Kind::Switch { default: false },
        },
        heading("places", "Where it shows", None),
        place("default-view", "Default view"),
        place("theater", "Theater mode"),
        place("full-screen", "Full screen"),
        place("light-theme", "Light theme"),
        heading("page", "Page", None),
        percent(
            "text-shade",
            "Shade behind text",
            "Keeps text easy to read when the glow is bright.",
            0.0,
            100.0,
            60.0,
        ),
    ],
};

pub struct AmbientLight;

impl Extension for AmbientLight {
    fn info(&self) -> &'static Info {
        &INFO
    }

    fn has_video(&self) -> bool {
        false
    }

    fn has_branding(&self) -> bool {
        false
    }
}

const fn heading(id: &'static str, name: &'static str, description: Option<&'static str>) -> OptionInfo {
    OptionInfo { id, name, description, kind: Kind::Heading }
}

const fn percent(
    id: &'static str,
    name: &'static str,
    description: &'static str,
    min: f64,
    max: f64,
    default: f64,
) -> OptionInfo {
    let description = if description.is_empty() { None } else { Some(description) };
    OptionInfo { id, name, description, kind: Kind::Number { min, max, step: 1.0, unit: "%", default } }
}

const fn place(id: &'static str, name: &'static str) -> OptionInfo {
    OptionInfo { id, name, description: None, kind: Kind::Switch { default: true } }
}

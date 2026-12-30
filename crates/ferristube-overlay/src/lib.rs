mod key;
mod look;
mod playing;
mod server;
mod title_file;

use ferristube_extension::{Choice, Extension, Info, Kind, OptionInfo, Options};

pub use key::new_key;
pub use look::{Colors, Look, Style};
pub use playing::{Picture, Playing};
pub use server::{Server, StartError, free_port};
pub use title_file::TitleFile;

const STYLE: &str = "style";
const COLORS: &str = "colors";
const PICTURE: &str = "picture";
const CHANNEL: &str = "channel";
const PROGRESS: &str = "progress";
const FADES: &str = "fades";
const FADES_AFTER: &str = "fades-after";
pub const PORT: &str = "port";
pub const TITLE_FILE: &str = "title-file";

// Not used by any program that people stream with, and below the ports that Windows hands out by itself.
pub const DEFAULT_PORT: u16 = 28470;
// The ones below belong to the system.
const LOWEST_PORT: u16 = 1024;

pub static INFO: Info = Info {
    id: "overlay",
    name: "OBS overlay",
    description: "Shows in OBS what you're watching: the title, the channel, the picture and how far it is. Only programs on this computer can get it. Private and unlisted videos and ads never show.",
    credit: None,
    license: None,
    is_on_by_default: false,
    options: &[
        heading("look", "How it looks", None),
        OptionInfo {
            id: STYLE,
            name: "Style",
            description: None,
            kind: Kind::Choice {
                choices: &[
                    Choice { id: "card", name: "Card" },
                    Choice { id: "bar", name: "Bar" },
                    Choice { id: "text", name: "Text only" },
                ],
                default: "card",
            },
        },
        OptionInfo {
            id: COLORS,
            name: "Background",
            description: None,
            kind: Kind::Choice {
                choices: &[
                    Choice { id: "dark", name: "Dark" },
                    Choice { id: "light", name: "Light" },
                    Choice { id: "clear", name: "None" },
                ],
                default: "dark",
            },
        },
        switch(PICTURE, "Picture", None, true),
        switch(CHANNEL, "Channel", None, true),
        switch(PROGRESS, "Progress", None, true),
        switch(FADES, "Fade out while paused", None, true),
        OptionInfo {
            id: FADES_AFTER,
            name: "Fade out after",
            description: None,
            kind: Kind::Number { min: 0.0, max: 60.0, step: 1.0, unit: "s", default: 10.0 },
        },
        heading("connection", "Connection", None),
        OptionInfo {
            id: PORT,
            name: "Port",
            description: Some("Only change it if another program uses this one. The address changes along."),
            // The default one.
            kind: Kind::Text { hint: "28470" },
        },
        heading("other", "Other programs", None),
        switch(
            TITLE_FILE,
            "Write the title to a text file",
            Some("For programs that can't show a web page. The file is empty while nothing plays."),
            false,
        ),
    ],
};

const fn heading(id: &'static str, name: &'static str, description: Option<&'static str>) -> OptionInfo {
    OptionInfo { id, name, description, kind: Kind::Heading }
}

const fn switch(id: &'static str, name: &'static str, description: Option<&'static str>, default: bool) -> OptionInfo {
    OptionInfo { id, name, description, kind: Kind::Switch { default } }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Choices {
    pub look: Look,
    pub port: u16,
    pub writes_title: bool,
}

impl Choices {
    pub fn read(options: &Options) -> Self {
        let is_on = |id| options.is_on(&INFO, id);
        let style = match options.choice(&INFO, STYLE) {
            "bar" => Style::Bar,
            "text" => Style::Text,
            _ => Style::Card,
        };
        let port = options.text(&INFO, PORT).trim().parse().ok().filter(|port| *port >= LOWEST_PORT);
        Self {
            look: Look {
                style,
                colors: match options.choice(&INFO, COLORS) {
                    "light" => Colors::Light,
                    "clear" => Colors::Clear,
                    _ => Colors::Dark,
                },
                has_picture: is_on(PICTURE) && style != Style::Text,
                has_channel: is_on(CHANNEL),
                has_progress: is_on(PROGRESS),
                fades_after: is_on(FADES).then(|| options.number(&INFO, FADES_AFTER) as u32),
            },
            port: port.unwrap_or(DEFAULT_PORT),
            writes_title: is_on(TITLE_FILE),
        }
    }
}

pub struct Overlay;

impl Extension for Overlay {
    fn info(&self) -> &'static Info {
        &INFO
    }

    fn has_video(&self) -> bool {
        false
    }

    fn has_branding(&self) -> bool {
        false
    }

    fn is_available(&self, option: &str, options: &Options) -> bool {
        match option {
            PICTURE => options.choice(&INFO, STYLE) != "text",
            FADES_AFTER => options.is_on(&INFO, FADES),
            _ => true,
        }
    }

    fn search_words(&self, option: &str) -> &'static str {
        match option {
            PORT => "obs stream twitch server address browser source",
            TITLE_FILE => "obs stream twitch txt now playing song streamlabs",
            _ => "obs stream twitch now playing widget browser source streamlabs recording",
        }
    }
}

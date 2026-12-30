mod connection;
mod status;
mod watching;

use std::sync::Arc;

use ferristube_extension::{Choice, Extension, Info, Kind, OptionInfo, Options};

pub use status::Status;
pub use watching::Watching;

const SHOWS: &str = "shows";
const BUTTON: &str = "button";
const NAME: &str = "name";
const OWN_NAME: &str = "own-name";
const LINE: &str = "line";

pub static INFO: Info = Info {
    id: "discord",
    name: "Discord status",
    description: "Shows on your Discord profile what you're watching, while it plays. Private and unlisted videos are never shown.",
    credit: None,
    license: None,
    is_on_by_default: false,
    options: &[
        OptionInfo {
            id: SHOWS,
            name: "People see",
            description: None,
            kind: Kind::Choice {
                choices: &[
                    Choice { id: "video", name: "The video and its channel" },
                    Choice { id: "app", name: "Only that you're watching something" },
                ],
                default: "video",
            },
        },
        OptionInfo {
            id: NAME,
            name: "Name",
            description: Some("What your profile shows you watching, like \"Watching YouTube\"."),
            kind: Kind::Choice {
                choices: &[
                    Choice { id: "app", name: "FerrisTube" },
                    Choice { id: "youtube", name: "YouTube" },
                    Choice { id: "own", name: "Your own" },
                ],
                default: "app",
            },
        },
        OptionInfo { id: OWN_NAME, name: "Your own name", description: None, kind: Kind::Text { hint: "FerrisTube" } },
        OptionInfo {
            id: LINE,
            name: "In the member list",
            description: Some("What a server's member list shows below your name."),
            kind: Kind::Choice {
                choices: &[
                    Choice { id: "video", name: "The video's title" },
                    Choice { id: "channel", name: "The channel" },
                    Choice { id: "name", name: "The name above" },
                ],
                default: "video",
            },
        },
        OptionInfo {
            id: BUTTON,
            name: "\"Watch on YouTube\" button",
            description: Some("Opens the same video. Only there if people see which one it is."),
            kind: Kind::Switch { default: true },
        },
    ],
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Choices {
    pub shows_video: bool,
    pub has_button: bool,
    // Nothing leaves it to Discord, which knows the app as FerrisTube.
    pub name: Option<Arc<str>>,
    pub line: Line,
}

// What the member list says.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Line {
    Video,
    Channel,
    Name,
}

impl Choices {
    pub fn read(options: &Options) -> Self {
        let name = match options.choice(&INFO, NAME) {
            "youtube" => "YouTube",
            "own" => options.text(&INFO, OWN_NAME).trim(),
            _ => "",
        };
        Self {
            shows_video: shows_video(options),
            has_button: options.is_on(&INFO, BUTTON),
            name: (!name.is_empty()).then(|| name.into()),
            line: match options.choice(&INFO, LINE) {
                "channel" => Line::Channel,
                "name" => Line::Name,
                _ => Line::Video,
            },
        }
    }
}

fn shows_video(options: &Options) -> bool {
    options.choice(&INFO, SHOWS) == "video"
}

pub struct DiscordStatus;

impl Extension for DiscordStatus {
    fn info(&self) -> &'static Info {
        &INFO
    }

    fn is_available(&self, option: &str, options: &Options) -> bool {
        match option {
            OWN_NAME => options.choice(&INFO, NAME) == "own",
            LINE | BUTTON => shows_video(options),
            _ => true,
        }
    }

    fn search_words(&self, option: &str) -> &'static str {
        match option {
            NAME | OWN_NAME => "rpc rich presence watching custom",
            _ => "rpc rich presence",
        }
    }

    fn has_video(&self) -> bool {
        false
    }

    fn has_branding(&self) -> bool {
        false
    }
}

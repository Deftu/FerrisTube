mod covers;
mod handles;
mod mode;

use ferristube_extension::{Extension, Info, Kind, OptionInfo, Options};

pub use covers::{Cover, Covers};
pub use handles::{find_handle, replace_handles};
pub use mode::{Choices, Mode};

const WITH_BROADCASTS: &str = "with-obs";

// The files of the programs that people stream and record with.
pub const BROADCASTERS: &[&str] =
    &["obs64.exe", "obs32.exe", "obs.exe", "Streamlabs Desktop.exe", "Streamlabs OBS.exe", "obs", "streamlabs desktop"];

const COVERS: [(&str, Cover); 7] = [
    ("account", Cover::Account),
    ("pages", Cover::Pages),
    ("subscriptions", Cover::Subscriptions),
    ("titles", Cover::Titles),
    ("notifications", Cover::Notifications),
    ("typing", Cover::Typing),
    ("related", Cover::Related),
];

pub static INFO: Info = Info {
    id: "streamer",
    name: "Streamer mode",
    description: "Keeps your account and your personal pages off the screen while you stream or record.",
    credit: None,
    license: None,
    is_on_by_default: false,
    options: &[
        OptionInfo { id: "start", name: "When to turn on", description: None, kind: Kind::Heading },
        switch(
            WITH_BROADCASTS,
            "Turn on while OBS or Streamlabs is running",
            "It turns off again when you close them. FerrisTube looks at the names of running programs, and nothing else about them.",
            true,
        ),
        OptionInfo {
            id: "hide",
            name: "While it's on",
            description: Some("All of this comes back when you turn Streamer mode off."),
            kind: Kind::Heading,
        },
        switch(
            "account",
            "Hide your account",
            "Your name, handle, email and picture. Your own comments and channel say \u{201c}You\u{201d}.",
            true,
        ),
        switch(
            "pages",
            "Cover personal pages",
            "Home, Subscriptions, your history, playlists, videos and downloads. Click Show to see one until you leave it.",
            true,
        ),
        switch("subscriptions", "Fold away your subscriptions", "The list of channels in the guide.", true),
        switch("titles", "Cover private and unlisted titles", "On the video page and in the window's title.", true),
        switch(
            "notifications",
            "No notifications",
            "Nothing pops up, and the bell has no number. You see what came in the meantime afterwards.",
            true,
        ),
        switch("typing", "No search suggestions", "They can show what you searched for before.", true),
        switch(
            "related",
            "Cover related videos",
            "And the video that plays next. YouTube picks them by what you watch.",
            false,
        ),
    ],
};

pub struct Streamer;

impl Extension for Streamer {
    fn info(&self) -> &'static Info {
        &INFO
    }

    fn has_video(&self) -> bool {
        false
    }

    fn has_branding(&self) -> bool {
        false
    }

    fn search_words(&self, option: &str) -> &'static str {
        match option {
            WITH_BROADCASTS => "stream twitch privacy automatic record recording",
            _ => "obs stream twitch privacy record recording personal hide blur",
        }
    }
}

impl Choices {
    pub fn read(options: &Options) -> Self {
        let mut covers = Covers::default();
        for (id, cover) in COVERS {
            if options.is_on(&INFO, id) {
                covers.add(cover);
            }
        }
        Self { covers, starts_with_broadcasts: options.is_on(&INFO, WITH_BROADCASTS) }
    }
}

const fn switch(id: &'static str, name: &'static str, description: &'static str, default: bool) -> OptionInfo {
    OptionInfo { id, name, description: Some(description), kind: Kind::Switch { default } }
}

use ferristube_extension::{Choice, Kind, OptionInfo, Options, SegmentAction};

use crate::INFO;

pub struct Category {
    // What SponsorBlock calls it, and the id of its option.
    pub id: &'static str,
    pub short_name: &'static str,
    pub colour: u32,
}

// Names, colours and defaults are the ones of SponsorBlock's browser extension.
pub static CATEGORIES: [Category; 9] = [
    Category { id: "sponsor", short_name: "Sponsor", colour: 0x00d400 },
    Category { id: "selfpromo", short_name: "Self Promotion", colour: 0xffff00 },
    Category { id: "interaction", short_name: "Interaction Reminder", colour: 0xcc00ff },
    Category { id: "intro", short_name: "Intermission", colour: 0x00ffff },
    Category { id: "outro", short_name: "Endcards/Credits", colour: 0x0202ed },
    Category { id: "preview", short_name: "Preview/Recap", colour: 0x008fd6 },
    Category { id: "hook", short_name: "Hook/Greetings", colour: 0x395699 },
    Category { id: "filler", short_name: "Tangents", colour: 0x7300ff },
    Category { id: "music_offtopic", short_name: "Non-Music", colour: 0xff9900 },
];

pub static OPTIONS: [OptionInfo; 9] = [
    option("sponsor", "Sponsor", "Paid promotions and ads.", "skip"),
    option("selfpromo", "Unpaid/Self Promotion", "Merchandise, donations, and shoutouts nobody paid for.", "off"),
    option("interaction", "Interaction Reminder (Subscribe)", "Short reminders to like, subscribe or follow.", "off"),
    option("intro", "Intermission/Intro Animation", "Pauses, still frames and intros with nothing in them.", "off"),
    option("outro", "Endcards/Credits", "Credits, and the end cards of the video.", "off"),
    option("preview", "Preview/Recap", "Clips of what's coming up, or of an earlier video.", "off"),
    option("hook", "Hook/Greetings", "Spoken trailers for the video, greetings and goodbyes.", "off"),
    option("filler", "Tangents/Jokes", "Side stories and jokes. This skips a lot.", "off"),
    option("music_offtopic", "Music: Non-Music Section", "The parts of a music video without music.", "off"),
];

const fn option(id: &'static str, name: &'static str, description: &'static str, default: &'static str) -> OptionInfo {
    OptionInfo { id, name, description: Some(description), kind: Kind::Choice { choices: &CHOICES, default } }
}

static CHOICES: [Choice; 4] = [
    Choice { id: "skip", name: "Skip automatically" },
    Choice { id: "ask", name: "Show a skip button" },
    Choice { id: "show", name: "Only mark it" },
    Choice { id: "off", name: "Off" },
];

pub fn action(options: &Options, category: &Category) -> Option<SegmentAction> {
    match options.choice(&INFO, category.id) {
        "skip" => Some(SegmentAction::Skip),
        "ask" => Some(SegmentAction::Ask),
        "show" => Some(SegmentAction::Show),
        _ => None,
    }
}

pub struct Info {
    // Names the extension in the settings file, so it can't change.
    pub id: &'static str,
    pub name: &'static str,
    pub description: &'static str,
    // Whose data it shows. Shown with a link next to the switch.
    pub credit: Option<(&'static str, &'static str)>,
    // What that data may be used under.
    pub license: Option<(&'static str, &'static str)>,
    // The user's choice always wins.
    pub is_on_by_default: bool,
    pub options: &'static [OptionInfo],
}

pub struct OptionInfo {
    pub id: &'static str,
    pub name: &'static str,
    pub description: Option<&'static str>,
    pub kind: Kind,
}

pub enum Kind {
    // Has no value. It names the options below it.
    Heading,
    Switch { default: bool },
    Choice { choices: &'static [Choice], default: &'static str },
    Number { min: f64, max: f64, step: f64, unit: &'static str, default: f64 },
    // An API key, say. The app keeps it with the sign-in, never in `Options`. The link is where to get one.
    Secret { link: (&'static str, &'static str) },
    // A few words that the user types. The hint is what an empty field says.
    Text { hint: &'static str },
    // Things that the user adds one by one. The hint is what an empty field says.
    List { of: Entries, hint: &'static str },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Entries {
    Words,
    Channels,
}

pub struct Choice {
    pub id: &'static str,
    pub name: &'static str,
}

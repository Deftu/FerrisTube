use std::error::Error;
use std::fmt::{Display, Formatter, Result};

use ferristube_package::text::clean;
use semver::Version;

use crate::font::FontFault;
use crate::limits::{DEPTH, FAULTS, FILE, LABEL, LIST, NAMES, TEXT};

// Of a stranger's words in our sentences.
const QUOTED: usize = 40;

#[derive(Clone, Debug, PartialEq)]
pub struct Fault {
    // In the theme's text, from 1. None if it's about the whole file, or about a font.
    pub line: Option<u32>,
    pub problem: Problem,
}

#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub enum Problem {
    TooLarge,
    Encoding,
    Syntax,
    Number,
    TooDeep,
    TooManyNames,
    LongList,
    Twice { name: String },
    NoFormat,
    NewerFormat,
    NoApp,
    OlderApp { needs: Version, own: Version },
    Missing { name: String },
    Unknown { name: String, place: String, near: Option<String> },
    Wanted { place: String, what: Wanted },
    Range { place: String, least: f64, most: f64, says: f64 },
    // One of our values doesn't go with what the theme has beside it.
    Beside { place: String, least: f64, most: f64 },
    Color { says: String },
    Code { says: String },
    NoPalette,
    Circle { name: String },
    SeenThrough { name: String },
    Pair { name: &'static str, partner: &'static str },
    BlackAlone,
    Faint { name: String, below: String, variant: &'static str, ratio: f32, least: f32, better: String },
    Hopeless { name: String, light: String, dark: String, variant: &'static str },
    Id { says: String },
    TakenId { says: String },
    TakenName { says: String },
    Label { name: &'static str },
    Description,
    Website { place: String },
    Package { what: String },
    FontsInText,
    TooManyFonts { most: usize },
    NoFontFile { name: String },
    UnusedFile { name: String },
    SameWeight { family: String, weight: u16 },
    Font { file: String, fault: FontFault },
    More,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Wanted {
    Group,
    Number,
    Text,
    Flag,
    Corner,
    Press,
    Font,
    Level,
    Curve,
    Shadows,
    Version,
    Files,
}

impl Display for Wanted {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> Result {
        formatter.write_str(match self {
            Self::Group => "a group in curly brackets",
            Self::Number => "a number",
            Self::Text => "text in quotes",
            Self::Flag => "true or false",
            Self::Corner => "a number or \"full\"",
            Self::Press => "\"fade\", \"ripple\", \"shrink\" or \"none\"",
            Self::Font => "\"roboto\", \"roboto-condensed\", \"system\", \"serif\", \"mono\" or a name from \"fonts\"",
            Self::Level => "0, 1, 2 or 3",
            Self::Curve => "a list of four numbers from 0 to 1",
            Self::Shadows => "a list with up to 4 levels, each with up to 3 shadows",
            Self::Version => "a version such as \"1.0.0\"",
            Self::Files => "a list of files such as \"fonts/Name.ttf\"",
        })
    }
}

impl Display for Problem {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> Result {
        match self {
            Self::TooLarge => write!(formatter, "The text of a theme can have {} KB at most.", FILE >> 10),
            Self::Encoding => formatter.write_str("This isn't text in UTF-8. Save it again with that encoding."),
            Self::Syntax => formatter.write_str(
                "This isn't valid JSON. Look for a missing comma, quote or bracket here or on the line above.",
            ),
            Self::Number => formatter.write_str("This number is too large."),
            Self::TooDeep => write!(formatter, "There are more than {DEPTH} brackets inside of each other."),
            Self::TooManyNames => write!(formatter, "A group can have {NAMES} names at most."),
            Self::LongList => write!(formatter, "A list can have {LIST} entries at most."),
            Self::Twice { name } => write!(formatter, "\"{name}\" is here twice."),
            Self::NoFormat => formatter.write_str("This isn't a theme. A theme begins with \"theme\": 1."),
            Self::NewerFormat => formatter.write_str("This theme needs a newer FerrisTube."),
            Self::NoApp => {
                formatter.write_str("\"app\" has to say which FerrisTube the theme needs, such as \"0.3.0\".")
            }
            Self::OlderApp { needs, own } => {
                write!(formatter, "This theme needs FerrisTube {needs} or newer, and this is {own}.")
            }
            Self::Missing { name } => write!(formatter, "\"{name}\" is missing."),
            Self::Unknown { name, place, near } => {
                match place.as_str() {
                    "" => write!(formatter, "A theme has no \"{name}\".")?,
                    place => write!(formatter, "\"{place}\" has no \"{name}\".")?,
                }
                near.as_ref().map_or(Ok(()), |near| write!(formatter, " Did you mean \"{near}\"?"))
            }
            Self::Wanted { place, what } => write!(formatter, "\"{place}\" has to be {what}."),
            Self::Range { place, least, most, says } => {
                let (least, most) = (short(*least), short(*most));
                write!(formatter, "\"{place}\" can be {least} to {most}, and this says {says}.")
            }
            Self::Beside { place, least, most } => {
                write!(formatter, "This also needs \"{place}\" with {} to {}.", short(*least), short(*most))
            }
            Self::Color { says } => write!(
                formatter,
                "\"{says}\" isn't a colour. Use a code such as #3ea6ff, a name from \"colors\", or a tone such as \
                 primary-40."
            ),
            Self::Code { says } => {
                write!(formatter, "\"{says}\" isn't a colour code. Tones are made from one such as #1f6f8b.")
            }
            Self::NoPalette => formatter.write_str(
                "A tone such as primary-40 needs \"palette\", which says the colour that tones are made from.",
            ),
            Self::Circle { name } => write!(formatter, "The colour \"{name}\" leads back to itself."),
            Self::SeenThrough { name } => {
                write!(formatter, "\"{name}\" has to be a full colour, because nothing may show through it.")
            }
            Self::Pair { name, partner } => {
                write!(formatter, "\"{name}\" needs \"{partner}\" beside it, which is the colour of what lies on it.")
            }
            Self::BlackAlone => formatter.write_str("\"black\" only changes \"dark\", so a theme with it needs both."),
            Self::Faint { name, below, variant, ratio, least, better } => write!(
                formatter,
                "\"{name}\" is too faint on \"{below}\" in \"{variant}\": {ratio:.1} to 1, and it needs {least}. \
                 \"{better}\" would be readable."
            ),
            Self::Hopeless { name, light, dark, variant } => write!(
                formatter,
                "\"{name}\" is too faint in \"{variant}\". No lightness of it is readable on both \"{light}\" and \
                 \"{dark}\", so make those more alike."
            ),
            Self::Id { says } => write!(
                formatter,
                "\"{says}\" can't be an id. Use 3 to 40 small letters, digits and hyphens, with a letter first."
            ),
            Self::TakenId { says } => {
                write!(formatter, "The id \"{says}\" belongs to a theme that comes with FerrisTube.")
            }
            Self::TakenName { says } => {
                write!(formatter, "FerrisTube has a font called \"{says}\" already. Choose another name.")
            }
            Self::Label { name } => write!(formatter, "\"{name}\" needs one line with {LABEL} characters at most."),
            Self::Description => write!(formatter, "\"description\" needs 1 to {TEXT} characters."),
            Self::Website { place } => write!(formatter, "\"{place}\" has to start with https://."),
            Self::Package { what } => write!(formatter, "The package can't be used: {what}."),
            Self::FontsInText => formatter.write_str("Only a package can bring fonts. This file is a single text."),
            Self::TooManyFonts { most } => write!(formatter, "A theme can't have more than {most} of these."),
            Self::NoFontFile { name } => write!(formatter, "The package has no \"{name}\"."),
            Self::UnusedFile { name } => {
                write!(formatter, "The package has \"{name}\", but \"fonts\" doesn't name it.")
            }
            Self::SameWeight { family, weight } => {
                write!(formatter, "\"{family}\" has two files with the weight {weight}.")
            }
            Self::Font { file, fault } => write!(formatter, "\"{file}\" can't be used. {fault}"),
            Self::More => formatter.write_str("There is more, but fix these first."),
        }
    }
}

impl Display for Fault {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> Result {
        match self.line {
            Some(line) => write!(formatter, "Line {line}: {}", self.problem),
            None => self.problem.fmt(formatter),
        }
    }
}

// Never empty when it's an error. In the order of their lines.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Faults(Vec<Fault>);

impl Faults {
    pub fn iter(&self) -> impl Iterator<Item = &Fault> {
        self.0.iter()
    }

    pub(crate) fn add(&mut self, line: u32, problem: Problem) {
        self.push(Fault { line: Some(line), problem });
    }

    pub(crate) fn add_whole(&mut self, problem: Problem) {
        self.push(Fault { line: None, problem });
    }

    // The same value is read for each variant.
    fn push(&mut self, fault: Fault) {
        if !self.0.contains(&fault) && self.0.len() <= FAULTS {
            self.0.push(fault);
        }
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub(crate) fn sorted(mut self) -> Self {
        let has_more = self.0.len() > FAULTS;
        self.0.truncate(FAULTS);
        self.0.sort_by_key(|fault| fault.line.unwrap_or(0));
        if has_more {
            self.add_whole(Problem::More);
        }
        self
    }
}

impl Display for Faults {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> Result {
        for (index, fault) in self.0.iter().enumerate() {
            if index > 0 {
                formatter.write_str("\n")?;
            }
            fault.fmt(formatter)?;
        }
        Ok(())
    }
}

impl Error for Faults {}

fn short(number: f64) -> f64 {
    (number * 100.0).round() / 100.0
}

// A stranger's words, so that they can't look like ours.
pub(crate) fn quoted(text: &str) -> String {
    let mut short: String = text.chars().take(QUOTED).map(|sign| if sign == '\n' { ' ' } else { sign }).collect();
    clean(&mut short);
    if text.chars().count() > QUOTED {
        short.push('…');
    }
    short
}

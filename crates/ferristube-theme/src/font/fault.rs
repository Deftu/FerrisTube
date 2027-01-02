use std::fmt::{Display, Formatter, Result};

use crate::limits::{GLYPHS, UNITS};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum FontFault {
    NoFont,
    OpenType,
    Collection,
    Web,
    Variable,
    Slanted,
    Restricted,
    Damaged,
    Units,
    TooMany,
    TooDetailed,
    Missing(char),
    Empty(char),
    Lines,
    Width,
    Reach,
    Kerning,
}

impl Display for FontFault {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> Result {
        match self {
            Self::NoFont => formatter.write_str("It isn't a font."),
            Self::OpenType => formatter.write_str(
                "Its letters are in the format of .otf files. Many fonts also come as .ttf, so use that one.",
            ),
            Self::Collection => formatter.write_str("It has several fonts in it. Use a .ttf file with one."),
            Self::Web => formatter.write_str("It's packed for websites. Use the .ttf file."),
            Self::Variable => formatter.write_str(
                "It's a variable font. Use the files with one weight each, which are often in a folder called \
                 \"static\".",
            ),
            Self::Slanted => {
                formatter.write_str("It's italic. Leave it out, because FerrisTube slants letters itself.")
            }
            Self::Restricted => formatter.write_str("It says that nobody may pass it on with something else."),
            Self::Damaged => formatter.write_str("It's damaged."),
            Self::Units => {
                write!(
                    formatter,
                    "Its letters have to be drawn on a grid of {} to {} units.",
                    UNITS.start(),
                    UNITS.end()
                )
            }
            Self::TooMany => write!(formatter, "It has more than {GLYPHS} letters and signs."),
            Self::TooDetailed => formatter.write_str("Its letters have too many points."),
            Self::Missing(sign) => write!(formatter, "It has no \"{sign}\". It needs A to Z, a to z and 0 to 9."),
            Self::Empty(sign) => write!(formatter, "Nobody could see its \"{sign}\"."),
            Self::Lines => formatter.write_str("It says that its lines are far higher or lower than its letters."),
            Self::Width => formatter.write_str("One of its letters is far too wide or too narrow."),
            Self::Reach => formatter.write_str("One of its letters reaches far into other lines."),
            Self::Kerning => formatter.write_str("It has too many distances between pairs of letters."),
        }
    }
}

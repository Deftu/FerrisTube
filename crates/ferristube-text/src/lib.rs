mod fill;
mod language;

mod texts {
    include!(concat!(env!("OUT_DIR"), "/texts.rs"));
}

use std::fmt::{Display, Formatter, Result};

pub use crate::fill::Count;
#[cfg(feature = "made-up")]
pub use crate::language::try_on;
pub use crate::language::{Translated, choose, is_right_to_left, translated};
pub use crate::texts::*;

// A text without places. Only a number, so that it can be a constant and everybody who passes it on needs no language.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Text(u16);

impl Text {
    // In the language that is chosen now. Nothing is allocated or searched, so this may be called while drawing.
    pub fn get(self) -> &'static str {
        language::own(self.0).unwrap_or_else(|| self.english())
    }

    pub fn english(self) -> &'static str {
        texts::ENGLISH[usize::from(self.0)]
    }
}

impl Display for Text {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> Result {
        formatter.write_str(self.get())
    }
}

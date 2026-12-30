use std::error::Error;
use std::fmt::{Display, Formatter, Result as FmtResult};

use crate::limits::MEMORY;

// Why an extension was stopped, in words for the person who installed it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Trouble {
    TooSlow,
    TooMuchMemory,
    TooManyCalls,
    TooMuchAtOnce,
    Crashed,
    // It passed the checks when it was installed, and doesn't any more.
    Unusable,
}

impl Display for Trouble {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> FmtResult {
        match self {
            Self::TooSlow => formatter.write_str("It took too long to answer."),
            Self::TooMuchMemory => write!(formatter, "It needed more than {} MB of memory.", MEMORY >> 20),
            Self::TooManyCalls => formatter.write_str("It asked FerrisTube for too much in a short time."),
            Self::TooMuchAtOnce => formatter.write_str("It sent FerrisTube too much at once."),
            Self::Crashed => formatter.write_str("It crashed."),
            Self::Unusable => formatter.write_str("It doesn't work with this version of FerrisTube."),
        }
    }
}

// What ends a call from the outside.
#[derive(Clone, Copy, Debug)]
pub enum Halt {
    Stopped,
    Trouble(Trouble),
}

impl Display for Halt {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> FmtResult {
        match self {
            Self::Stopped => formatter.write_str("It was switched off."),
            Self::Trouble(trouble) => trouble.fmt(formatter),
        }
    }
}

impl Error for Halt {}

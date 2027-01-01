use std::sync::Arc;

use jiff::Timestamp;
use semver::Version;
use url::Url;

use crate::destination::Loaded;
use crate::package::Package;
use crate::problem::ProblemKind;
use crate::source::Home;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct State {
    // The last check that worked, also before this start.
    pub checked: Option<Timestamp>,
    pub is_checking: bool,
    // Only from a check that the person asked for.
    pub check_problem: Option<ProblemKind>,
    pub load_problem: Option<ProblemKind>,
    // Whether to tell the person about what's available without being asked.
    pub is_news: bool,
    pub stage: Stage,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub enum Stage {
    #[default]
    Nothing,
    Available(Arc<Offer>),
    // `loaded` counts bytes, up to the size of the package.
    Loading {
        offer: Arc<Offer>,
        loaded: u64,
    },
    Ready {
        offer: Arc<Offer>,
        loaded: Loaded,
    },
}

#[derive(Debug)]
pub struct Offer {
    pub version: Version,
    // For people, with what's new.
    pub page: Url,
    pub way: Way,
    // Where its files are. The first one had the list.
    pub(crate) homes: Vec<Home>,
}

// Where it was found doesn't matter: the version and the package are signed.
impl PartialEq for Offer {
    fn eq(&self, other: &Self) -> bool {
        self.version == other.version && self.way == other.way
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Way {
    Install(Package),
    // This copy can't install it by itself.
    Page,
    SystemTooOld { needed: String },
}

impl Stage {
    pub fn offer(&self) -> Option<&Arc<Offer>> {
        match self {
            Self::Nothing => None,
            Self::Available(offer) | Self::Loading { offer, .. } | Self::Ready { offer, .. } => Some(offer),
        }
    }
}

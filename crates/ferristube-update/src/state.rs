use std::sync::Arc;

use jiff::Timestamp;
use semver::Version;
use url::Url;

use crate::destination::Loaded;
use crate::package::Package;
use crate::problem::ProblemKind;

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

#[derive(Debug, PartialEq)]
pub struct Offer {
    pub version: Version,
    // For people, with what's new.
    pub page: Url,
    pub way: Way,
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

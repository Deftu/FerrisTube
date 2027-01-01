use std::sync::Arc;

use reqwest::Client;
use semver::Version;

use crate::kind::Kind;
use crate::list::{Fit, List};
use crate::problem::{Problem, ProblemKind};
use crate::source::Source;
use crate::state::{Offer, Way};
use crate::web::{follow_once, small_file};

const LIST: &str = "update.json";
const SIGNATURE: &str = "update.json.minisig";
const LARGEST_LIST: usize = 64 << 10;
const LARGEST_SIGNATURE: usize = 4 << 10;

pub struct Check {
    pub client: Client,
    pub source: Source,
    pub running: Version,
    pub kind: Option<Kind>,
    pub system: String,
}

impl Check {
    // Nothing if there's no newer version.
    pub async fn run(self: Arc<Self>) -> Result<Option<Offer>, Problem> {
        let (client, source) = (&self.client, &self.source);
        let newest = source.version(&follow_once(client, source.latest()?).await?)?;
        let Some(version) = newest.filter(|version| version.cmp_precedence(&self.running).is_gt()) else {
            return Ok(None);
        };
        let list = small_file(client, source.file(&version, LIST)?, LARGEST_LIST).await?;
        let signature = small_file(client, source.file(&version, SIGNATURE)?, LARGEST_SIGNATURE).await?;
        let signature = String::from_utf8(signature)
            .map_err(|_| Problem::new(ProblemKind::NotGenuine, "the signature isn't text"))?;
        // Nothing is read from the list before this.
        source.check(&list, &signature)?;
        let list = List::read(&list)?;
        // Otherwise an old list, which has a good signature too, could pass for a new one.
        if list.version != version {
            return Err(Problem::not_genuine(format!("the list of {} under {version}", list.version)));
        }
        let way = match self.kind.map(|kind| list.find(kind, &self.system)).transpose()? {
            Some(Fit::Package(package)) => Way::Install(package),
            Some(Fit::SystemTooOld { needed }) => Way::SystemTooOld { needed },
            Some(Fit::Missing) | None => Way::Page,
        };
        Ok(Some(Offer { page: source.page(&version)?, version, way }))
    }
}

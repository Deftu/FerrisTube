use std::iter::once;
use std::sync::Arc;
use std::time::Duration;

use futures::StreamExt;
use futures::stream::FuturesUnordered;
use reqwest::Client;
use semver::Version;
use tokio::time::{Instant, timeout_at};
use url::Url;

use crate::kind::Kind;
use crate::list::{Fit, List};
use crate::problem::Problem;
use crate::source::{Home, Source};
use crate::state::{Offer, Way};
use crate::web::{follow_once, small_file};

const LIST: &str = "update.json";
const SIGNATURE: &str = "update.json.minisig";
const LARGEST_LIST: usize = 64 << 10;
const LARGEST_SIGNATURE: usize = 4 << 10;
// Once one address has answered, the others get three times as long as it took. One that hangs must not hold people up.
const SHORTEST_WAIT: Duration = Duration::from_secs(3);
const LONGEST_WAIT: Duration = Duration::from_secs(10);

pub struct Check {
    pub client: Client,
    pub source: Source,
    pub running: Version,
    pub kind: Option<Kind>,
    pub system: String,
}

pub struct Found {
    // Nothing if there's no newer version.
    pub newest: Option<Offer>,
    answered: Vec<Home>,
}

impl Found {
    // Whether `offer` from an earlier check still counts. If only the address that had it is silent now, nobody has taken
    // it back.
    pub fn keeps(&self, offer: &Offer) -> bool {
        let is_silent = offer.homes.first().is_some_and(|home| !self.answered.contains(home));
        self.newest.as_ref().map_or(is_silent, |newest| newest == offer || is_silent && newest.version < offer.version)
    }
}

impl Check {
    pub async fn run(self: Arc<Self>) -> Result<Found, Problem> {
        let (start, mut end, mut answered) = (Instant::now(), None::<Instant>, Vec::new());
        let (mut newest, mut first) = (None::<(usize, Offer)>, None::<(usize, Problem)>);
        let ask = async |(place, home)| (place, self.ask(home).await);
        let mut asked: FuturesUnordered<_> = self.source.homes().iter().enumerate().map(ask).collect();
        // All of them, even if one has an answer: an old one is rightly signed too, and would hold people back.
        loop {
            let answer = match end {
                Some(end) => timeout_at(end, asked.next()).await.unwrap_or_default(),
                None => asked.next().await,
            };
            let Some((place, answer)) = answer else { break };
            match answer {
                Ok(found) => {
                    let wait = (start.elapsed() * 3).clamp(SHORTEST_WAIT, LONGEST_WAIT);
                    end.get_or_insert_with(|| Instant::now() + wait);
                    answered.extend(self.source.homes().get(place).cloned());
                    let is_better = |offer: &Offer| {
                        newest.as_ref().is_none_or(|(other, newest)| {
                            offer.version.cmp(&newest.version).then(other.cmp(&place)).is_gt()
                        })
                    };
                    if let Some(offer) = found.filter(is_better) {
                        newest = Some((place, offer));
                    }
                }
                Err(problem) => {
                    log::info!("{:?}: {problem}", self.source.homes().get(place));
                    if first.as_ref().is_none_or(|(other, _)| place < *other) {
                        first = Some((place, problem));
                    }
                }
            }
        }
        match first {
            Some((_, problem)) if end.is_none() => Err(problem),
            _ => Ok(Found { newest: newest.map(|(_, offer)| offer), answered }),
        }
    }

    // The newest version with its page, as `home` knows it. Nothing if there are no releases.
    async fn newest(&self, home: &Home) -> Result<Option<(Version, Url)>, Problem> {
        let homes = self.source.homes();
        let mut url = home.latest()?;
        // One can send on to another. People may be shown the page, so it has to be at an address that we know.
        for _ in homes {
            let target = follow_once(&self.client, url).await?;
            let named = homes.iter().find(|home| home.has(&target)).unwrap_or(home);
            if target != named.latest()? {
                let Some(version) = named.version(&target)? else { return Ok(None) };
                let page = named.page(&version)?;
                return Ok(Some((version, page)));
            }
            url = target;
        }
        Err(Problem::unreadable("the link to the newest release leads in a circle"))
    }

    async fn ask(&self, home: &Home) -> Result<Option<Offer>, Problem> {
        let client = &self.client;
        let newest = self.newest(home).await?;
        let Some((version, page)) = newest.filter(|(version, _)| version.cmp_precedence(&self.running).is_gt()) else {
            return Ok(None);
        };
        let list = small_file(client, home.file(&version, LIST)?, LARGEST_LIST).await?;
        let signature = small_file(client, home.file(&version, SIGNATURE)?, LARGEST_SIGNATURE).await?;
        // Nothing is read from the list before this.
        self.source.check(&list, &String::from_utf8_lossy(&signature))?;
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
        let others = self.source.homes().iter().filter(|other| *other != home);
        let homes = once(home).chain(others).cloned().collect();
        Ok(Some(Offer { version, page, way, homes }))
    }
}

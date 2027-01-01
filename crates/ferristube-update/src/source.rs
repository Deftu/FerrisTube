use anyhow::{Context, Result, bail, ensure};
use minisign_verify::{PublicKey, Signature};
use semver::Version;
use url::Url;

use crate::problem::Problem;

// Where releases are, and who may sign them.
pub struct Source {
    // Without a slash at the end.
    releases: String,
    keys: Vec<PublicKey>,
}

impl Source {
    // `releases` is the page with all releases. A key is the text of a `.pub` file of minisign, or its last line.
    // A signature from any of them will do.
    pub fn new(releases: &str, keys: &[&str]) -> Result<Self> {
        let url = Url::parse(releases).context("reading the address of the releases")?;
        ensure!(url.scheme() == "https", "releases have to come over HTTPS");
        ensure!(url.query().is_none() && url.fragment().is_none(), "the address of the releases has extra parts");
        ensure!(!keys.is_empty(), "no key to check updates with");
        let keys = keys.iter().map(|key| {
            let key = key.trim().lines().last().unwrap_or_default();
            PublicKey::from_base64(key).context("reading a public key")
        });
        Ok(Self { releases: url.as_str().trim_end_matches('/').to_owned(), keys: keys.collect::<Result<_>>()? })
    }

    pub(crate) fn latest(&self) -> Result<Url, Problem> {
        parse(&format!("{}/latest", self.releases))
    }

    pub(crate) fn page(&self, version: &Version) -> Result<Url, Problem> {
        parse(&format!("{}/tag/v{version}", self.releases))
    }

    pub(crate) fn file(&self, version: &Version, name: &str) -> Result<Url, Problem> {
        parse(&format!("{}/download/v{version}/{name}", self.releases))
    }

    // From where `latest` leads. Nothing if there are no releases.
    pub(crate) fn version(&self, target: &Url) -> Result<Option<Version>, Problem> {
        let read = || {
            let Some(rest) = target.as_str().strip_prefix(&self.releases) else { bail!("it leads elsewhere") };
            if matches!(rest, "" | "/") {
                return Ok(None);
            }
            let tag = rest.strip_prefix("/tag/v").context("it isn't a release")?;
            let version = Version::parse(tag)?;
            // The order of two builds of one version means nothing, and a finished app never gets a test version.
            ensure!(version.pre.is_empty() && version.build.is_empty(), "{version} isn't a finished version");
            Ok(Some(version))
        };
        read().map_err(|error| Problem::unreadable(format!("the link to the newest release: {error:#}")))
    }

    pub(crate) fn check(&self, bytes: &[u8], signature: &str) -> Result<(), Problem> {
        let signature = Signature::decode(signature)
            .map_err(|error| Problem::not_genuine(format!("reading the signature: {error}")))?;
        if self.keys.iter().any(|key| key.verify(bytes, &signature, false).is_ok()) {
            Ok(())
        } else {
            Err(Problem::not_genuine("the signature isn't from any of our keys"))
        }
    }
}

fn parse(url: &str) -> Result<Url, Problem> {
    Url::parse(url).map_err(|error| Problem::unreadable(format!("the address {url}: {error}")))
}

use anyhow::{Context, Result, bail, ensure};
use minisign_verify::{PublicKey, Signature};
use semver::Version;
use url::Url;

use crate::problem::Problem;

// All are asked, and the highest version that is rightly signed counts. Each has to answer the same addresses below it as
// GitHub does, or send on to those of another one in this list.
pub const RELEASES: &[&str] =
    &["https://github.com/Deftu/FerrisTube/releases", "https://ferristube.deftu.dev/releases"];
// The public keys of those who may sign a release, as `Source::new` takes them. Signed with either, a list counts.
pub const KEYS: &[&str] = &[include_str!("../keys/a.pub"), include_str!("../keys/b.pub")];

// How the file of signatures begins each of them.
const SIGNATURE_START: &str = "untrusted comment:";
const SIGNATURE_LINES: usize = 4;

// Where releases are, and who may sign them.
pub struct Source {
    homes: Vec<Home>,
    keys: Vec<PublicKey>,
}

// A page with all releases, without a slash at the end.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Home(String);

impl Source {
    // `releases` are pages with all releases. A key is the text of a `.pub` file of minisign, or its last line.
    // A signature from any of them will do.
    pub fn new(releases: &[&str], keys: &[&str]) -> Result<Self> {
        ensure!(!releases.is_empty(), "no address to look for updates at");
        ensure!(!keys.is_empty(), "no key to check updates with");
        let keys = keys.iter().map(|key| {
            let key = key.trim().lines().last().unwrap_or_default();
            PublicKey::from_base64(key).context("reading a public key")
        });
        let homes = releases.iter().map(|releases| Home::new(releases));
        Ok(Self { homes: homes.collect::<Result<_>>()?, keys: keys.collect::<Result<_>>()? })
    }

    pub(crate) fn homes(&self) -> &[Home] {
        &self.homes
    }

    // `signatures` has any number of minisign's files, one after the other. One that's right is enough, so that a key can be
    // replaced while some people only know the old one.
    pub(crate) fn check(&self, bytes: &[u8], signatures: &str) -> Result<(), Problem> {
        let lines: Vec<&str> = signatures.lines().collect();
        let is_right = |start: usize| {
            let end = lines.len().min(start + SIGNATURE_LINES);
            let signature = Signature::decode(&lines[start..end].join("\n"));
            signature.is_ok_and(|signature| self.keys.iter().any(|key| key.verify(bytes, &signature, false).is_ok()))
        };
        let mut starts = (0..lines.len()).filter(|&line| lines[line].starts_with(SIGNATURE_START));
        if starts.any(is_right) {
            Ok(())
        } else {
            Err(Problem::not_genuine("there's no signature from any of our keys"))
        }
    }
}

impl Home {
    fn new(releases: &str) -> Result<Self> {
        let url = Url::parse(releases).context("reading the address of the releases")?;
        ensure!(url.scheme() == "https", "releases have to come over HTTPS");
        ensure!(url.query().is_none() && url.fragment().is_none(), "the address of the releases has extra parts");
        Ok(Self(url.as_str().trim_end_matches('/').to_owned()))
    }

    pub(crate) fn latest(&self) -> Result<Url, Problem> {
        parse(&format!("{}/latest", self.0))
    }

    pub(crate) fn page(&self, version: &Version) -> Result<Url, Problem> {
        parse(&format!("{}/tag/v{version}", self.0))
    }

    pub(crate) fn file(&self, version: &Version, name: &str) -> Result<Url, Problem> {
        parse(&format!("{}/download/v{version}/{name}", self.0))
    }

    pub(crate) fn has(&self, url: &Url) -> bool {
        url.as_str().starts_with(&*self.0)
    }

    // From where `latest` leads. Nothing if there are no releases.
    pub(crate) fn version(&self, target: &Url) -> Result<Option<Version>, Problem> {
        let read = || {
            let Some(rest) = target.as_str().strip_prefix(&*self.0) else { bail!("it leads elsewhere") };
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
}

fn parse(url: &str) -> Result<Url, Problem> {
    Url::parse(url).map_err(|error| Problem::unreadable(format!("the address {url}: {error}")))
}

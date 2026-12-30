use std::fmt::{Display, Formatter, Result as FmtResult};

use anyhow::{Error, Result, bail, ensure};
use serde::{Deserialize, Serialize};
use url::{Host, Url};

// Names that only mean something in someone's own network.
const LOCAL: [&str; 6] = ["localhost", "local", "internal", "lan", "home", "arpa"];

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct Site(String);

impl Site {
    pub fn is_at(&self, address: &Url) -> bool {
        address.host_str() == Some(&self.0)
    }
}

// Over TLS, on the usual port, and without a name and password in the address.
pub fn is_safe(address: &Url) -> bool {
    address.scheme() == "https"
        && address.port().is_none()
        && address.username().is_empty()
        && address.password().is_none()
}

impl TryFrom<String> for Site {
    type Error = Error;

    fn try_from(name: String) -> Result<Self> {
        let Ok(Host::Domain(host)) = Host::parse(&name) else { bail!("\"{name}\" isn't the name of a site") };
        let is_allowed = |byte: u8| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'-');
        ensure!(host.bytes().all(is_allowed), "\"{name}\" isn't the full name of one site");
        ensure!(host == name, "the site \"{name}\" has to be written as \"{host}\"");
        let is_local = host.rsplit('.').next().is_none_or(|last| LOCAL.contains(&last));
        ensure!(host.contains('.') && !host.ends_with('.') && !is_local, "\"{name}\" isn't a site on the internet");
        Ok(Self(host))
    }
}

impl From<Site> for String {
    fn from(site: Site) -> Self {
        site.0
    }
}

impl Display for Site {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> FmtResult {
        formatter.write_str(&self.0)
    }
}

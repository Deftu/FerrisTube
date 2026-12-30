use url::Url;

const HOSTS: &[&str] = &["youtube.com", "ytimg.com", "ggpht.com", "googleusercontent.com"];

// Nothing if the address isn't on one of YouTube's own hosts.
pub fn own_address(address: &str) -> Option<Url> {
    let url = Url::parse(address).ok()?;
    let host = url.host_str()?;
    let is_own =
        HOSTS.iter().any(|own| host.strip_suffix(own).is_some_and(|rest| rest.is_empty() || rest.ends_with('.')));
    (is_own && url.scheme() == "https" && url.port().is_none()).then_some(url)
}

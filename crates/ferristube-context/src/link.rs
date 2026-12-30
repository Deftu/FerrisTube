use url::Url;

const LONGEST: usize = 2048;

// Only pages on the web. A plain `http` address is asked for over `https`, as browsers do.
pub fn web(address: &str) -> Option<Url> {
    if address.len() > LONGEST {
        return None;
    }
    let mut url = Url::parse(address.trim()).ok()?;
    if url.scheme() == "http" {
        url.set_scheme("https").ok()?;
    }
    let is_plain = url.scheme() == "https" && url.username().is_empty() && url.password().is_none();
    (is_plain && url.domain().is_some_and(|domain| domain.contains('.'))).then_some(url)
}

pub fn host(url: &Url) -> &str {
    let host = url.host_str().unwrap_or_default();
    host.strip_prefix("www.").unwrap_or(host)
}

pub fn is_under(host: &str, site: &str) -> bool {
    host.strip_suffix(site).is_some_and(|rest| rest.is_empty() || rest.ends_with('.'))
}

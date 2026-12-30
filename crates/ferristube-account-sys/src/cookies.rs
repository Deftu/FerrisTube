use url::Url;

// Whether a page gets the cookies of this domain and path. The dot before a domain, which says that the hosts below it
// count too, is already gone on a Mac. So they always count here.
pub fn is_sent_to(page: &Url, domain: &str, path: &str) -> bool {
    let above = page.host_str().and_then(|host| host.strip_suffix(domain.trim_start_matches('.')));
    above.is_some_and(|above| above.is_empty() || above.ends_with('.')) && page.path().starts_with(path)
}

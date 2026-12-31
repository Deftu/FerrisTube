use url::Url;

// Where Google sends whoever has signed in. A phone goes on to an address of its own. `accounts.youtube.com` is only a
// step on the way, where some of the cookies are still missing.
pub const LANDING_HOSTS: [&str; 3] = ["www.youtube.com", "m.youtube.com", "youtube.com"];

pub fn has_landed(address: &str) -> bool {
    let is_there =
        |url: Url| url.scheme() == "https" && url.host_str().is_some_and(|host| LANDING_HOSTS.contains(&host));
    Url::parse(address).is_ok_and(is_there)
}

// YouTube keeps the language and the country of a browser in this cookie, beside other things.
const NAME: &str = "PREF";

// What the person chose in the app, by the names that the cookie has for it: `hl` and `gl`.
pub type Choices<'a> = [(&'static str, &'a str)];

// With the choices in place of what the cookie says, or added to the cookies if it's missing.
pub fn header<'a>(cookies: impl Iterator<Item = (&'a str, &'a str)>, choices: &Choices) -> String {
    let mut is_missing = !choices.is_empty();
    let mut pairs = Vec::new();
    for (name, value) in cookies {
        if name == NAME && !choices.is_empty() {
            is_missing = false;
            pairs.push(format!("{NAME}={}", with(value, choices)));
        } else {
            pairs.push(format!("{name}={value}"));
        }
    }
    if is_missing {
        pairs.push(format!("{NAME}={}", with("", choices)));
    }
    pairs.join("; ")
}

// What to keep of a cookie in an answer. It can have the choices that it was asked with, and they aren't the cookie's.
pub fn received(name: &str, old: Option<&str>, new: &str, choices: &Choices) -> String {
    if name != NAME || choices.is_empty() {
        return new.to_owned();
    }
    let keys: Vec<_> = choices.iter().map(|(key, _)| *key).collect();
    let own: Vec<_> = keys.iter().filter_map(|key| Some((*key, value(old?, key)?))).collect();
    with(&without(new, &keys), &own)
}

fn with(cookie: &str, choices: &Choices) -> String {
    let keys: Vec<_> = choices.iter().map(|(key, _)| *key).collect();
    let kept = without(cookie, &keys);
    let chosen = choices.iter().map(|(key, value)| format!("{key}={value}"));
    (!kept.is_empty()).then_some(kept).into_iter().chain(chosen).collect::<Vec<_>>().join("&")
}

fn without(cookie: &str, keys: &[&str]) -> String {
    let parts = cookie.split('&').filter(|part| !part.is_empty() && !keys.contains(&key(part)));
    parts.collect::<Vec<_>>().join("&")
}

fn value<'a>(cookie: &'a str, name: &str) -> Option<&'a str> {
    cookie.split('&').filter(|part| key(part) == name).find_map(|part| Some(part.split_once('=')?.1))
}

fn key(part: &str) -> &str {
    part.split_once('=').map_or(part, |(key, _)| key)
}

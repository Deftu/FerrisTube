use std::borrow::Cow;

// What only tells YouTube who shared a link, and from where.
const CODES: [&str; 3] = ["si", "pp", "feature"];
const SITES: [&str; 3] = ["youtube.com", "youtu.be", "youtube-nocookie.com"];

// Leaves anything alone that isn't a link to YouTube.
pub fn clean_link(text: &str) -> Cow<'_, str> {
    let is_link = !text.contains(char::is_whitespace);
    let Some((address, rest)) = text.split_once('?').filter(|(address, _)| is_link && is_youtube(address)) else {
        return text.into();
    };
    let (query, place) = rest.split_once('#').map_or((rest, None), |(query, place)| (query, Some(place)));
    let is_code = |part: &&str| CODES.contains(&part.split('=').next().unwrap_or_default());
    if !query.split('&').any(|part| is_code(&part)) {
        return text.into();
    }
    let mut clean = address.to_owned();
    for (index, part) in query.split('&').filter(|part| !is_code(part)).enumerate() {
        clean.push(if index == 0 { '?' } else { '&' });
        clean.push_str(part);
    }
    if let Some(place) = place {
        clean.push('#');
        clean.push_str(place);
    }
    clean.into()
}

fn is_youtube(address: &str) -> bool {
    let Some(rest) = address.strip_prefix("https://").or_else(|| address.strip_prefix("http://")) else { return false };
    let host = rest.split('/').next().unwrap_or_default();
    SITES.iter().any(|site| host.strip_suffix(site).is_some_and(|start| start.is_empty() || start.ends_with('.')))
}

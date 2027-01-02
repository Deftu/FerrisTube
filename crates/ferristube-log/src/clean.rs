use std::borrow::Cow;
use std::env::home_dir;
use std::net::{Ipv4Addr, Ipv6Addr};
use std::sync::LazyLock;

use regex::{Captures, Regex, Replacer};

use crate::logger::is_detailed;

// The last net. What is logged shouldn't have any of this in the first place, but errors of others can quote anything.
struct Net {
    encoded_address: Regex,
    file: Regex,
    address: Regex,
    bare_address: Regex,
    query: Regex,
    header: Regex,
    scheme: Regex,
    secret: Regex,
    code: Regex,
    quoted: Regex,
    parsed: Regex,
    mail: Regex,
    handle: Regex,
    hardware: Regex,
    near: Regex,
    v6: Regex,
    v4: Regex,
    home: Option<Regex>,
    people: Regex,
    long_path: Regex,
    path: Regex,
    own: Regex,
    place: Regex,
    named_id: Regex,
    long: Regex,
    id: Regex,
}

static NET: LazyLock<Net> = LazyLock::new(Net::new);

// What starts a path, and a path on another computer, from the root or on a drive. It ends before the reason of an error.
const PATH: &str = r#"(?i)(^|[\s"'`(=\[,{])(\\{2,}|/{2,})([\w.${}-]+[\\/]+[^"'`<>|:\r\n]*)|(^|[\s"'`(=\[,{:])/[^\s/"'`<>|:]+/[^"'`<>|:\r\n]*|(~|\b[a-z]:|/(?:storage|sdcard|mnt|media|volumes|users|home)\b)[\\/]+[^"'`<>|:\r\n]*"#;

// Without what could tell who the person is, or what they watch and search for.
pub fn clean(text: &str) -> Cow<'_, str> {
    NET.clean(text)
}

// For what "Detailed logging" has written.
pub fn without_ids(text: &str) -> String {
    let text = NET.named_id.replace_all(text, "$1 (ID left out)");
    NET.id.replace_all(&text, Once(&mut without_id)).into_owned()
}

fn regex(pattern: &str) -> Regex {
    Regex::new(pattern).expect("the pattern is fixed and correct")
}

impl Net {
    fn new() -> Self {
        Self {
            encoded_address: regex(r#"(?i)\bhttps?%3a[^\s"'<>]*"#),
            file: regex(r#"(?i)\bfile:[\\/]{2,}[^"'<>|\r\n]*"#),
            address: regex(
                r#"(?i)\b([a-z][a-z0-9+.-]{1,30}:)\\?/\\?/(\[[^\]\s]*\]|[^\s/?#"'<>|\\`{}()\[\],;]*)(:\d+)?([^\s"'<>|`]*)"#,
            ),
            bare_address: regex(r#"(?i)(^|[^\w/.-])((?:[a-z0-9-]+\.)+(?:com|be|net|org|app|dev|tv))(/[^\s"'<>|`]+)"#),
            query: regex(r#"\?[\w.~%-]+=[^\s"'<>]*|(?:[\w.%-]+=[^\s&"'<>]*&)+[^\s"'<>]*"#),
            header: regex(r#"(?i)\b((?:set-)?cookie|(?:proxy-)?authorization)(\\?"?\s*[:=]\s*)([^\r\n]*)"#),
            scheme: regex(r"(?i)\b(bearer|basic|sapisidhash|sapisid1phash|sapisid3phash)\s+[^\s,;]+"),
            secret: regex(
                r#"(?i)([\w-]*(?:token|secret|passw(?:or)?d|passphrase|api_?key|private_?key|session_?key|session_?id|signing_?key|sapisid|apisid|sidcc|sidts|psid|hsid|ssid|login_info|visitor_?data|visitor_?info\w*|signature|lsig|sparams|datasync_?id|gaia_?id)\w*|\bsid|\bsig|\bpot|\bkey|\bpin)(\\?["']?\s*(?:[:=]|\bis\b)\s*)(\\?["']?)([^\s"',;&}\]]+)"#,
            ),
            code: regex(
                r"(?i)\b((?:pairing|pair|device|user|tv|link|security|one-time)[ _-]?code\b[^\w]{0,4})[A-Za-z0-9][\w -]{2,}",
            ),
            quoted: regex(
                r#"(?i)\b(title|name|author|owner|artist|handle|username|display_?name|device_?name|friendly_?name|e?mail|query|search\w*|comment|playlist|channel|value)(\\?"?\s*[:=]\s*(?:Some\()?)\\?"(?:[^"\\]|\\.)*""#,
            ),
            parsed: regex(
                r#"(?i)\b(invalid (?:type|value): string |(?:unknown|duplicate) (?:variant|field) )(?:"(?:[^"\\]|\\.)*"|`[^`]*`)"#,
            ),
            mail: regex(r"(?i)[\w.+%-]+(?:@|%40)[\w-]+(?:\.[\w-]+)+"),
            handle: regex(r#"(^|[\s"'(/=:,])@[\w.·-]{3,}"#),
            hardware: regex(r"(?i)\b[0-9a-f]{2}(?:[:-][0-9a-f]{2}){5}\b"),
            // What a device calls itself at home.
            near: regex(r"(?i)\b[\w-]+\.(?:local|lan)\b"),
            v6: regex(r"(?i)[0-9a-f]{0,4}(?::[0-9a-f]{0,4}){2,7}(?:%\w+)?"),
            v4: regex(r"\b\d{1,3}(?:\.\d{1,3}){3}\b"),
            home: home(),
            people: regex(r#"(?i)([\\/]+(?:users|home)[\\/]+)[^\\/"'<>|:\r\n]+"#),
            long_path: regex(r"(?i)\\{2,}[?.]\\+(?:([a-z]:)|unc\\)?"),
            path: regex(PATH),
            own: regex(
                r"(?i)\b(?:deftu[\\/]+ferristube(?:[\\/]+(?:config|data|cache|logs)\b|[\\/]*$)|dev\.deftu\.ferristube\b|(?:config|cache|share|programs|program files)[\\/]+ferristube\b|ferristube\.app\b)",
            ),
            // The same on every computer.
            place: regex(
                r"(?i)^(?:[a-z]:[\\/]+windows|/+(?:usr|lib|lib32|lib64|etc|proc|sys|dev|system|app|youtubei))[\\/]",
            ),
            named_id: regex(r"\b(video|channel|playlist) [A-Za-z0-9_-]{11,}"),
            long: regex(r"[A-Za-z0-9_+/=%~.-]{20,}"),
            id: regex(r"[A-Za-z0-9_-]+"),
        }
    }

    fn clean<'a>(&self, text: &'a str) -> Cow<'a, str> {
        let mut text = Cow::Borrowed(text);
        let mut change = |regex: &Regex, to: &mut dyn FnMut(&Captures<'_>) -> String| {
            if let Cow::Owned(new) = regex.replace_all(&text, Once(to)) {
                text = Cow::Owned(new);
            }
        };
        change(&self.encoded_address, &mut |_| "an address".into());
        change(&self.file, &mut |_| "a file".into());
        change(&self.header, &mut header);
        change(&self.address, &mut address);
        change(&self.bare_address, &mut |found| format!("{}{}/...{}", &found[1], &found[2], split_end(&found[3]).1));
        change(&self.query, &mut |found| format!("?...{}", split_end(&found[0]).1));
        change(&self.scheme, &mut |found| format!("{} ...", &found[1]));
        change(&self.secret, &mut secret);
        change(&self.code, &mut |found| format!("{}...", &found[1]));
        change(&self.quoted, &mut |found| format!("{}{}\"...\"", &found[1], &found[2]));
        // What was in a file or an answer, in the words of the crate that reads JSON.
        change(&self.parsed, &mut |found| format!("{}\"...\"", &found[1]));
        change(&self.mail, &mut |_| "a mail address".into());
        change(&self.handle, &mut |found| format!("{}@...", &found[1]));
        change(&self.hardware, &mut |_| "a device".into());
        change(&self.near, &mut |_| "a device".into());
        change(&self.v6, &mut |found| if is_v6(&found[0]) { "a device".into() } else { found[0].into() });
        change(&self.v4, &mut |found| if is_v4(&found[0]) { "a device".into() } else { found[0].into() });
        if let Some(home) = &self.home {
            change(home, &mut |_| "~".into());
        }
        change(&self.long_path, &mut |found| found.get(1).map_or_else(|| r"\\".into(), |drive| drive.as_str().into()));
        change(&self.people, &mut |found| format!("{}...", &found[1]));
        change(&self.path, &mut |found| self.path(found));
        change(&self.long, &mut |found| if is_secret(&found[0]) { "a secret".into() } else { found[0].into() });
        if !is_detailed() {
            change(&self.id, &mut without_id);
        }
        text
    }

    fn path(&self, found: &Captures<'_>) -> String {
        let before = found.get(1).or(found.get(4)).map_or("", |before| before.as_str());
        let path = &found[0][before.len()..];
        // Our own folders say a lot about a fault, and what they are in may be named after somebody.
        if let Some(own) = self.own.find(path) {
            let is_usual = path.starts_with('~') && !path[..own.start()].contains("...");
            return if is_usual { found[0].into() } else { format!("{before}.../{}", &path[own.start()..]) };
        }
        if self.place.is_match(path) {
            return found[0].into();
        }
        let start = found.get(2).or(found.get(5)).map_or("", |start| start.as_str());
        format!("{before}{start}/...")
    }
}

// `replace_all` takes a function of its own, and this one is borrowed.
struct Once<'a>(&'a mut dyn FnMut(&Captures<'_>) -> String);

impl Replacer for Once<'_> {
    fn replace_append(&mut self, found: &Captures<'_>, to: &mut String) {
        to.push_str(&(self.0)(found));
    }
}

fn without_id(found: &Captures<'_>) -> String {
    if is_id(&found[0]) { "an ID".into() } else { found[0].into() }
}

// What comes after an address: "(https://example.com/a): timed out" goes on, and so does a list of them.
fn split_end(text: &str) -> (&str, &str) {
    let mut whole = text;
    while let Some(last) = whole.chars().next_back() {
        let is_end = match last {
            ':' | ',' | ';' => true,
            ')' => whole.matches(')').count() > whole.matches('(').count(),
            ']' => whole.matches(']').count() > whole.matches('[').count(),
            '}' => whole.matches('}').count() > whole.matches('{').count(),
            _ => false,
        };
        if !is_end {
            break;
        }
        whole = &whole[..whole.len() - 1];
    }
    text.split_at(whole.len())
}

// However its parts are separated, as Windows takes both, and JSON has two of them.
fn home() -> Option<Regex> {
    let home = home_dir()?;
    let parts: Vec<_> = home.to_str()?.split(['\\', '/']).filter(|part| !part.is_empty()).map(regex::escape).collect();
    let start = if home.to_str()?.starts_with('/') { "/" } else { "" };
    let case = if cfg!(windows) { "(?i)" } else { "" };
    (!parts.is_empty()).then(|| regex(&format!(r"{case}{start}{}\b", parts.join(r"[\\/]+"))))
}

// The host stays, as it says who was asked. Of the path, only what is the same for everybody.
fn address(found: &Captures<'_>) -> String {
    let (scheme, host, port) = (&found[1], &found[2], found.get(3).map_or("", |port| port.as_str()));
    let host = host.rsplit('@').next().unwrap_or_default();
    let (host, port) = match host.rsplit_once(':') {
        Some((host, number)) if port.is_empty() && !host.starts_with('[') => (host, format!(":{number}")),
        _ => (host, port.to_owned()),
    };
    let lower = host.to_ascii_lowercase();
    let bare = lower.trim_matches(['[', ']']);
    let is_here = matches!(bare, "localhost" | "127.0.0.1" | "::1");
    let is_number = bare.parse::<Ipv4Addr>().is_ok() || lower.starts_with('[');
    let is_near =
        is_number || !lower.contains('.') || [".local", ".lan", ".home", ".box"].iter().any(|end| lower.ends_with(end));
    let host = if lower.ends_with(".googlevideo.com") {
        // Its first part says where the person lives.
        "googlevideo.com"
    } else if is_near && !is_here && matches!(scheme.to_ascii_lowercase().as_str(), "http:" | "https:" | "ws:" | "wss:")
    {
        "a-device"
    } else {
        host
    };
    let (whole, rest) = split_end(&found[4]);
    let path = whole.split(['?', '#']).next().unwrap_or_default();
    let is_plain = |path: &str| path.bytes().all(|byte| byte.is_ascii_lowercase() || b"/_.0123456789".contains(&byte));
    let is_known = ["/youtubei/v1/", "/releases"].iter().any(|start| path.starts_with(start)) && is_plain(path);
    let path = match whole {
        "" | "/" => "",
        _ if is_known => path,
        _ => "/...",
    };
    format!("{scheme}//{host}{port}{path}{rest}")
}

// "the cookies: no access" is only about them.
fn header(found: &Captures<'_>) -> String {
    let is_about = found[1].to_ascii_lowercase().ends_with("cookie") && !found[3].contains('=');
    if is_about { found[0].into() } else { format!("{}{}...", &found[1], &found[2]) }
}

fn secret(found: &Captures<'_>) -> String {
    let (name, between, quote, value) = (&found[1], &found[2], &found[3], &found[4]);
    let is_value = between.contains('=')
        || !quote.is_empty()
        || value.bytes().any(|byte| byte.is_ascii_digit() || byte.is_ascii_uppercase());
    if is_value { format!("{name}{between}{quote}...") } else { found[0].into() }
}

// Versions have larger numbers, and the app's own servers are on this computer.
fn is_v4(text: &str) -> bool {
    text.parse::<Ipv4Addr>().is_ok_and(|address| !address.is_loopback() && !address.is_unspecified())
}

// `add::bad` would be one too.
fn is_v6(text: &str) -> bool {
    let bare = text.split('%').next().unwrap_or_default();
    let is_usual = bare.matches(':').count() > 3
        || ["fe80:", "fd", "fc", "2"].iter().any(|start| bare.to_ascii_lowercase().starts_with(start));
    bare.parse::<Ipv6Addr>().is_ok_and(|address| is_usual && !address.is_loopback())
}

fn is_secret(text: &str) -> bool {
    text.split(['/', '.']).any(|piece| {
        // `FerrisTube+0x1234567` is a place in a library.
        let piece = match piece.split_once("+0x") {
            Some((name, place)) if u64::from_str_radix(place, 16).is_ok() => name,
            _ => piece,
        };
        if piece.len() < 20 || (is_detailed() && is_channel(piece)) {
            return false;
        }
        let has = |is: fn(&u8) -> bool| piece.as_bytes().iter().any(is);
        let has_digit = has(u8::is_ascii_digit);
        (has_digit && has(u8::is_ascii_uppercase) && has(u8::is_ascii_lowercase))
            || (piece.len() >= 32 && piece.bytes().all(|byte| byte.is_ascii_hexdigit()))
            || (piece.len() >= 40 && has_digit)
            || (piece.len() >= 20 && is_jumbled(piece))
    })
}

fn is_channel(text: &str) -> bool {
    (text.len() == 24 && text.starts_with("UC")) || ((18..=41).contains(&text.len()) && text.starts_with("PL"))
}

// Videos have 11 letters, and the others begin in a way of their own.
fn is_id(text: &str) -> bool {
    let is_list =
        text.len() >= 13 && ["UC", "UU", "PL", "RD", "OL", "FL", "VL"].iter().any(|start| text.starts_with(start));
    // Formats of pictures, such as `Rgba16Float`.
    let is_format = ["Float", "Unorm", "Snorm", "Uint", "Sint"].iter().any(|end| text.ends_with(end));
    (text.len() == 11 || is_list) && !is_format && text.bytes().any(|byte| byte.is_ascii_uppercase()) && {
        let has_digit = text.bytes().any(|byte| byte.is_ascii_digit());
        let has_small = text.bytes().any(|byte| byte.is_ascii_lowercase());
        (has_digit && has_small) || (has_small && text.contains(['-', '_'])) || is_jumbled(text)
    }
}

// `InvalidData` is a name, and `dQwwYgWcXcQ` isn't: words have several small letters after a capital one.
fn is_jumbled(text: &str) -> bool {
    let bytes = text.as_bytes();
    let odd = bytes.windows(2).filter(|pair| pair[0].is_ascii_uppercase() && !pair[1].is_ascii_lowercase()).count();
    let short = bytes.windows(3).filter(|three| {
        three[0].is_ascii_uppercase() && three[1].is_ascii_lowercase() && three[2].is_ascii_uppercase()
    });
    let has_both = bytes.iter().any(u8::is_ascii_uppercase) && bytes.iter().any(u8::is_ascii_lowercase);
    has_both && odd + short.count() >= 2
}

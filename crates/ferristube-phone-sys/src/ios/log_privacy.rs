// The phone's log ends up in reports to Apple and others, so what somebody looks at must not be in it.

const WEB: [&str; 2] = ["https://", "http://"];
// Where iOS keeps the files of apps and of people.
const FILES: [&str; 2] = ["/var/", "/private/"];

// Leaves only the host of each web address, and nothing of the path of a file.
pub fn without_addresses(message: &str) -> String {
    let mut shown = String::with_capacity(message.len());
    let mut rest = message;
    while let Some((start, is_web)) = next(rest) {
        shown.push_str(&rest[..start]);
        let address = &rest[start..];
        let ends = |c: char| {
            c.is_whitespace() || matches!(c, '"' | '\'' | '`' | '\\' | '(' | ')' | '<' | '>' | '[' | ']' | '{' | '}')
        };
        let (address, after) = address.split_at(address.find(ends).unwrap_or(address.len()));
        if is_web {
            let host = address.find("://").map_or(0, |colon| colon + 3);
            let end = address[host..].find(['/', '?', '#']).map_or(address.len(), |end| host + end);
            shown.push_str(&address[..end]);
            if end < address.len() {
                shown.push_str("/...");
            }
        } else {
            shown.push_str("a file");
        }
        rest = after;
    }
    shown.push_str(rest);
    shown
}

// Where the next address begins, and whether it's one of the web.
fn next(text: &str) -> Option<(usize, bool)> {
    let first = |starts: [&str; 2]| starts.into_iter().filter_map(|start| text.find(start)).min();
    match (first(WEB), first(FILES)) {
        (Some(web), Some(file)) if file < web => Some((file, false)),
        (Some(web), _) => Some((web, true)),
        (None, file) => file.map(|file| (file, false)),
    }
}

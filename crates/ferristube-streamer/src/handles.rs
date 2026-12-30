use std::ops::Range;

// Where the first of `handles` is in a text, as a whole word. They start with an @.
pub fn find_handle(text: &str, handles: &[String]) -> Option<Range<usize>> {
    text.match_indices('@').find_map(|(start, _)| {
        let is_here = |handle: &&String| {
            let end = start + handle.len();
            let is_same = text.get(start..end).is_some_and(|part| part.eq_ignore_ascii_case(handle));
            // "@someone" is also how "@someoneelse" starts. A dot can end the sentence.
            let mut after = text.get(end..).unwrap_or_default().chars();
            is_same
                && match after.next() {
                    Some('.' | '·') => !after.next().is_some_and(char::is_alphanumeric),
                    Some(letter) => !letter.is_alphanumeric() && !matches!(letter, '_' | '-'),
                    None => true,
                }
        };
        handles.iter().find(is_here).map(|handle| start..start + handle.len())
    })
}

// Nothing if none of them is in it.
pub fn replace_handles(text: &str, handles: &[String], new: &str) -> Option<String> {
    let mut rest = text;
    let mut replaced = String::new();
    while let Some(found) = find_handle(rest, handles) {
        replaced.push_str(&rest[..found.start]);
        replaced.push_str(new);
        rest = &rest[found.end..];
    }
    (rest.len() != text.len()).then(|| replaced + rest)
}

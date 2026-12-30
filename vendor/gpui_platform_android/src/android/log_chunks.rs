// Changed for FerrisTube. See PATCHES.md.
//! Splitting long messages for logcat, which truncates each entry at about 4 KB.

/// The longest entry written to logcat, in bytes, under its ~4 KB limit with room
/// for the tag and header.
pub(crate) const MAX_ENTRY: usize = 4000;

/// Splits `message` into lines, and lines longer than `max` bytes into pieces of at
/// most `max` bytes cut at character boundaries, so no part is lost to truncation.
pub(crate) fn chunks(message: &str, max: usize) -> impl Iterator<Item = &str> {
    assert!(max >= 4, "a chunk must fit any UTF-8 character");
    message.lines().flat_map(move |mut line| {
        std::iter::from_fn(move || {
            if line.is_empty() {
                return None;
            }
            let mut end = line.len().min(max);
            while !line.is_char_boundary(end) {
                end -= 1;
            }
            let (chunk, rest) = line.split_at(end);
            line = rest;
            Some(chunk)
        })
    })
}

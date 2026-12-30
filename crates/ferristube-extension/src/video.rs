use std::ops::Range;

#[derive(Clone, Debug, Default)]
pub struct VideoExtras {
    pub segments: Vec<Segment>,
    pub dislikes: Option<Dislikes>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Segment {
    pub id: String,
    // In seconds.
    pub range: Range<f64>,
    pub name: &'static str,
    pub colour: u32,
    pub action: SegmentAction,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SegmentAction {
    Skip,
    // Shows a button that skips it.
    Ask,
    // Only marks it on the progress bar.
    Show,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Dislikes {
    pub likes: u64,
    pub dislikes: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Rating {
    None,
    Liked,
    Disliked,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Branding {
    pub title: Option<String>,
    pub thumbnail: Option<String>,
    // From the video itself. Whatever else the user wants to see comes first.
    pub frame: Option<String>,
}

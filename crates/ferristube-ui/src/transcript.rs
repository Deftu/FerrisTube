use std::ops::Range;

use ferristube_innertube::TranscriptLine;
use gpui::SharedString;

// A line of a transcript, ready to be drawn and searched.
pub struct TranscriptRow {
    pub text: SharedString,
    lowercase: String,
    pub time: SharedString,
    pub start: f64,
}

impl From<TranscriptLine> for TranscriptRow {
    fn from(line: TranscriptLine) -> Self {
        Self { lowercase: line.text.to_lowercase(), text: line.text.into(), time: line.time.into(), start: line.start }
    }
}

impl TranscriptRow {
    // Whether the words are in it, and where if that can be shown. They have to be in lowercase.
    pub fn find(&self, words: &str) -> Option<Option<Range<usize>>> {
        if words.is_empty() {
            return Some(None);
        }
        let start = self.lowercase.find(words)?;
        let part = start..start + words.len();
        // A few letters take up more or less room in lowercase.
        let fits = self.lowercase.len() == self.text.len() && self.text.get(part.clone()).is_some();
        Some(fits.then_some(part))
    }
}

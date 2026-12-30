use serde_json::Value;

use crate::info_panel::address;
use crate::json::{array, text};

// What a video is about, written by YouTube's AI. Every text is YouTube's own.
#[derive(Clone, Debug, PartialEq)]
pub struct Summary {
    // "Summary"
    pub label: String,
    // "AI-generated video summary"
    pub title: String,
    // "AI can make mistakes, so double-check it."
    pub note: Option<String>,
    pub help: Option<String>,
    pub text: String,
}

impl Summary {
    // The same box can hold other things, such as a video's chapters.
    pub(crate) fn read(expandable: &Value) -> Option<Self> {
        let paragraphs = array(&expandable["expandedContent"]["videoSummaryContentViewModel"]["paragraphs"]);
        let paragraphs: Vec<_> = paragraphs
            .iter()
            .filter_map(|paragraph| text(&paragraph["videoSummaryParagraphViewModel"]["text"]))
            .filter(|paragraph| !paragraph.is_empty())
            .collect();
        let header = &expandable["header"];
        Some(Self {
            label: text(&header["collapsedLabel"])?,
            // Without these words, nobody would know that a machine wrote it.
            title: text(&header["expandedTitle"]).filter(|title| !title.is_empty())?,
            note: text(&header["expandedSubtitle"]),
            help: address(&header["expandedSubtitleTapCommand"]),
            text: (!paragraphs.is_empty()).then(|| paragraphs.join("\n\n"))?,
        })
    }
}

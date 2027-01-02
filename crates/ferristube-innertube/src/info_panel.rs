use std::ops::Range;

use serde_json::Value;

use crate::json::{array, find, find_all, text};
use crate::rich_text::{Link, RichText, Target, TextEmoji, target};

// Background that YouTube itself adds below a video: about its topic, or who pays for its publisher.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct InfoPanel {
    pub title: Option<String>,
    // Whose words they are.
    pub source: Option<String>,
    pub text: RichText,
    pub url: Option<String>,
    pub note: RichText,
    // Why YouTube shows it.
    pub help: Option<String>,
}

// "How this was made" in the description, like "Made with AI".
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Making {
    pub heading: String,
    pub title: Option<String>,
    pub text: RichText,
    pub credit: RichText,
}

impl InfoPanel {
    // `results` is the column with the video's title.
    pub(crate) fn read_all(results: &Value) -> Vec<Self> {
        let (mut panels, mut old_panels) = (Vec::new(), Vec::new());
        find_all(results, "infoPanelContainerRenderer", &mut panels);
        find_all(results, "clarificationRenderer", &mut old_panels);
        let panels = panels.into_iter().filter_map(Self::read);
        panels.chain(old_panels.into_iter().filter_map(Self::read_old)).collect()
    }

    fn read(panel: &Value) -> Option<Self> {
        let content = &panel["content"]["infoPanelContentRenderer"];
        let mut paragraphs = array(&content["attributedParagraphs"]).iter().map(RichText::read);
        let paragraph = paragraphs.next().or_else(|| array(&content["paragraphs"]).first().map(RichText::read))?;
        let (source, paragraph) = split_source(paragraph);
        let url = [&content["sourceEndpoint"], &panel["headerEndpoint"]].into_iter().find_map(address);
        Self {
            title: text(&panel["title"]),
            source: source.or_else(|| text(&content["source"])),
            text: paragraph,
            url,
            note: RichText::read(&content["disclaimer"]),
            help: find(&panel["menu"], "menuNavigationItemRenderer")
                .and_then(|entry| address(&entry["navigationEndpoint"])),
        }
        .filled()
    }

    fn read_old(panel: &Value) -> Option<Self> {
        Self {
            title: text(&panel["contentTitle"]),
            source: text(&panel["source"]),
            text: RichText::read(&panel["text"]),
            url: address(&panel["endpoint"]),
            ..Self::default()
        }
        .filled()
    }

    fn filled(self) -> Option<Self> {
        (self.title.is_some() || !self.text.text.is_empty()).then_some(self)
    }
}

impl Making {
    pub(crate) fn read(panels: &Value) -> Option<Self> {
        let section = find(panels, "howThisWasMadeSectionViewModel")?;
        Some(Self {
            heading: text(&section["sectionTitle"])?,
            title: text(&section["bodyHeader"]),
            text: RichText::read(&section["bodyText"]),
            credit: RichText::read(&section["attributionText"]),
        })
    }
}

pub(crate) fn address(command: &Value) -> Option<String> {
    match target(command, "")? {
        Target::Web(url) => Some(url),
        _ => None,
    }
}

// The text begins with its source, as in "Wikipedia • The Apollo program…".
fn split_source(paragraph: RichText) -> (Option<String>, RichText) {
    const MARK: &str = " • ";
    const LONGEST: usize = 100;
    let parts = paragraph.text.split_once(MARK).filter(|(source, _)| source.len() <= LONGEST);
    let Some((source, rest)) = parts else { return (None, paragraph) };
    let start = source.len() + MARK.len();
    let moved = |range: &Range<usize>| Some(range.start.checked_sub(start)?..range.end - start);
    let links = paragraph.links.iter().filter_map(|link| Some(Link { range: moved(&link.range)?, ..link.clone() }));
    let emojis = paragraph.emojis.iter();
    let emojis = emojis.filter_map(|emoji| Some(TextEmoji { range: moved(&emoji.range)?, ..emoji.clone() }));
    (Some(source.to_owned()), RichText { text: rest.into(), links: links.collect(), emojis: emojis.collect() })
}

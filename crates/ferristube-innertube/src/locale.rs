use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};

use crate::api::YouTube;
use crate::json::{find, find_all, text};

// What the person has chosen for every request. YouTube itself decides on what is missing.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Locale {
    pub language: Option<String>,
    pub region: Option<String>,
    pub is_restricted: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LocaleChoice {
    pub code: String,
    pub name: String,
}

// What YouTube's own account menu offers.
#[derive(Clone, Debug)]
pub struct LocaleMenu {
    pub languages: Vec<LocaleChoice>,
    pub regions: Vec<LocaleChoice>,
    // The codes that the requests have now.
    pub language: String,
    pub region: String,
}

impl YouTube {
    // The one that the requests have now.
    pub async fn language(&self) -> Result<String> {
        Ok(self.config().await?.language.clone())
    }

    pub async fn locale_menu(&self) -> Result<LocaleMenu> {
        let config = self.config().await?;
        let response = self.web_as(&config, "account/account_menu", json!({})).await;
        let response = response.context("loading the languages and locations")?;
        let mut links = Vec::new();
        find_all(&response, "compactLinkRenderer", &mut links);
        // A row that opens a list has the whole list in it.
        let mut rows = Vec::new();
        for link in links {
            find_all(link, "compactLinkRenderer", &mut rows);
        }
        let languages = choices(&rows, "selectLanguageCommand", "hl");
        let regions = choices(&rows, "selectCountryCommand", "gl");
        ensure!(!languages.is_empty() && !regions.is_empty(), "YouTube's menu has no languages or locations");
        Ok(LocaleMenu { languages, regions, language: config.language.clone(), region: config.region.clone() })
    }
}

// Without the kinds of them that a region has of its own.
const LANGUAGES: [&str; 74] = [
    "af", "am", "ar", "as", "az", "be", "bg", "bn", "bs", "ca", "cs", "da", "de", "el", "en", "es", "et", "eu", "fa",
    "fi", "fil", "fr", "gl", "gu", "hi", "hr", "hu", "hy", "id", "is", "it", "iw", "ja", "ka", "kk", "km", "kn", "ko",
    "ky", "lo", "lt", "lv", "mk", "ml", "mn", "mr", "ms", "my", "ne", "nl", "no", "or", "pa", "pl", "pt", "ro", "ru",
    "si", "sk", "sl", "sq", "sr", "sv", "sw", "ta", "te", "th", "tr", "uk", "ur", "uz", "vi", "zh", "zu",
];

// The language of YouTube's that comes first among those that a system lists, like "de-AT" or "zh-Hant-TW". Nothing if
// YouTube has none of them.
pub fn closest_language<T: AsRef<str>>(wanted: impl IntoIterator<Item = T>) -> Option<&'static str> {
    wanted.into_iter().find_map(|tag| closest(tag.as_ref()))
}

fn closest(tag: &str) -> Option<&'static str> {
    let mut parts = tag.split(['-', '_']);
    let language = parts.next()?.to_ascii_lowercase();
    // What follows a single letter says something else, like which calendar.
    let (mut script, mut region) = (String::new(), String::new());
    for part in parts.take_while(|part| part.len() > 1) {
        match part.len() {
            4 => script = part.to_ascii_lowercase(),
            2 | 3 => region = part.to_ascii_uppercase(),
            _ => {}
        }
    }
    Some(match (&*language, &*region) {
        ("zh", "HK" | "MO") => "zh-HK",
        ("zh", "TW") => "zh-TW",
        ("zh", _) => {
            if script == "hant" {
                "zh-TW"
            } else {
                "zh-CN"
            }
        }
        ("en", "GB" | "IE" | "AU" | "NZ" | "ZA") => "en-GB",
        ("en", "IN") => "en-IN",
        ("es", "US") => "es-US",
        ("es", region) if !matches!(region, "" | "ES") => "es-419",
        ("fr", "CA") => "fr-CA",
        ("pt", region) if !matches!(region, "" | "BR") => "pt-PT",
        ("sr", _) if script == "latn" => "sr-Latn",
        ("he", _) => "iw",
        ("nb" | "nn", _) => "no",
        ("in", _) => "id",
        ("tl", _) => "fil",
        (language, _) => LANGUAGES.into_iter().find(|known| *known == language)?,
    })
}

fn choices(rows: &[&Value], command: &str, code: &str) -> Vec<LocaleChoice> {
    let rows = rows.iter().filter_map(|row| {
        let code = find(&row["serviceEndpoint"], command)?[code].as_str()?.to_owned();
        Some(LocaleChoice { code, name: text(&row["title"])? })
    });
    rows.collect()
}

// Written for FerrisTube. See PATCHES.md.
use cosmic_text::{Fallback, FontSystem, fontdb::Database};
use unicode_script::Script;

/// The fonts of Android, which `cosmic-text` doesn't know. They're mapped into memory, not read.
pub(crate) fn font_system() -> FontSystem {
    let mut fonts = Database::new();
    fonts.load_fonts_dir("/system/fonts");
    fonts.load_fonts_dir("/product/fonts");
    fonts.set_sans_serif_family("Roboto");
    fonts.set_serif_family("Noto Serif");
    fonts.set_monospace_family("Droid Sans Mono");
    let locale = sys_locale::get_locale().unwrap_or_else(|| "en-US".into());
    FontSystem::new_with_locale_and_db_and_fallback(locale, fonts, AndroidFallback)
}

struct AndroidFallback;

impl Fallback for AndroidFallback {
    fn common_fallback(&self) -> &[&'static str] {
        &["Roboto", "Noto Color Emoji", "Noto Sans Symbols", "Noto Sans CJK JP"]
    }

    fn forbidden_fallback(&self) -> &[&'static str] {
        &[]
    }

    fn script_fallback(&self, script: Script, locale: &str) -> &[&'static str] {
        match script {
            Script::Han => han(locale),
            Script::Hiragana | Script::Katakana => &["Noto Sans CJK JP"],
            Script::Hangul => &["Noto Sans CJK KR"],
            Script::Bopomofo => &["Noto Sans CJK TC"],
            Script::Arabic => &["Noto Naskh Arabic UI", "Noto Naskh Arabic"],
            Script::Hebrew => &["Noto Sans Hebrew"],
            Script::Thai => &["Noto Sans Thai UI", "Noto Sans Thai"],
            Script::Lao => &["Noto Sans Lao UI", "Noto Sans Lao"],
            Script::Khmer => &["Noto Sans Khmer UI", "Noto Sans Khmer"],
            Script::Devanagari => &["Noto Sans Devanagari UI", "Noto Sans Devanagari"],
            Script::Bengali => &["Noto Sans Bengali UI", "Noto Sans Bengali"],
            Script::Tamil => &["Noto Sans Tamil UI", "Noto Sans Tamil"],
            Script::Telugu => &["Noto Sans Telugu UI", "Noto Sans Telugu"],
            Script::Malayalam => &["Noto Sans Malayalam UI", "Noto Sans Malayalam"],
            Script::Armenian => &["Noto Sans Armenian"],
            Script::Georgian => &["Noto Sans Georgian"],
            Script::Ethiopic => &["Noto Sans Ethiopic"],
            _ => &[],
        }
    }
}

// The same character looks different in each of these languages.
fn han(locale: &str) -> &'static [&'static str] {
    if locale.starts_with("ja") {
        &["Noto Sans CJK JP"]
    } else if locale.starts_with("ko") {
        &["Noto Sans CJK KR"]
    } else if locale.starts_with("zh") && ["Hant", "TW", "HK", "MO"].iter().any(|part| locale.contains(part)) {
        &["Noto Sans CJK TC"]
    } else {
        &["Noto Sans CJK SC"]
    }
}

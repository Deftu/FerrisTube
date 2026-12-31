use std::sync::Mutex;
use std::sync::PoisonError;

use ferristube_extension::{Choice, Entries, Info, Kind, OptionInfo};
use ferristube_wasm::{Manifest, SettingInfo, SettingKind};

// No built-in extension has a colon in its id, so nobody can take the place of one in the settings.
const PREFIX: &str = "user:";

// What an extension's options and keys are saved under.
pub fn saved_as(id: &str) -> String {
    format!("{PREFIX}{id}")
}

// The other way round. Nothing for a built-in extension.
pub fn id_of(saved_as: &str) -> Option<&str> {
    saved_as.strip_prefix(PREFIX)
}

struct Known {
    id: String,
    name: String,
    settings: Vec<SettingInfo>,
    info: &'static Info,
}

static KNOWN: Mutex<Vec<Known>> = Mutex::new(Vec::new());

// The controls in the settings are made for the built-in extensions, whose descriptions last as long as the program.
// These are never freed either, so each one is only made once.
pub fn info(manifest: &Manifest) -> &'static Info {
    let mut known = KNOWN.lock().unwrap_or_else(PoisonError::into_inner);
    let same = known
        .iter()
        .find(|known| known.id == manifest.id && known.name == manifest.name && known.settings == manifest.settings);
    if let Some(known) = same {
        return known.info;
    }
    let info: &'static Info = Box::leak(Box::new(Info {
        id: keep(&saved_as(&manifest.id)),
        name: keep(&manifest.name),
        description: "",
        credit: None,
        license: None,
        is_on_by_default: false,
        options: Box::leak(manifest.settings.iter().map(option).collect()),
    }));
    let (id, name, settings) = (manifest.id.clone(), manifest.name.clone(), manifest.settings.clone());
    known.push(Known { id, name, settings, info });
    info
}

fn option(setting: &SettingInfo) -> OptionInfo {
    let kind = match &setting.kind {
        SettingKind::Heading => Kind::Heading,
        SettingKind::Switch { default } => Kind::Switch { default: *default },
        SettingKind::Choice { choices, default } => {
            let choices = choices.iter().map(|choice| Choice { id: keep(&choice.id), name: keep(&choice.name) });
            Kind::Choice { choices: Box::leak(choices.collect()), default: keep(default) }
        }
        SettingKind::Number { min, max, step, unit, default } => {
            Kind::Number { min: *min, max: *max, step: *step, unit: keep(unit), default: *default }
        }
        SettingKind::Secret { label, address } => Kind::Secret { link: (keep(label), keep(address)) },
        SettingKind::Text { hint } => Kind::Text { hint: keep(hint) },
        SettingKind::List { hint } => Kind::List { of: Entries::Words, hint: keep(hint) },
    };
    let description = setting.description.as_deref().map(keep);
    OptionInfo { id: keep(&setting.id), name: keep(&setting.name), description, kind }
}

fn keep(text: &str) -> &'static str {
    Box::leak(text.into())
}

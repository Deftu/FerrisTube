use anyhow::{Result, ensure};
use ferristube_account::{Identity, ProfileKey};
use serde_json::{Deserializer, Value};

// What youtube.com's own page tells its scripts to send with every request.
#[derive(Clone, Debug)]
pub struct Config {
    // Whose page it was. The settings are wrong for anyone else.
    pub identity: Option<Identity>,
    pub client_version: String,
    pub visitor_data: String,
    pub language: String,
    pub region: String,
    pub is_signed_in: bool,
    // The page's own choice, unless the person has made one.
    pub profile: ProfileKey,
}

impl Config {
    pub fn read(page: &str, identity: Option<Identity>) -> Result<Self> {
        const CALL: &str = "ytcfg.set(";
        let blocks: Vec<Value> = page
            .match_indices(CALL)
            .filter_map(|(at, _)| Deserializer::from_str(&page[at + CALL.len()..]).into_iter::<Value>().next()?.ok())
            .filter(Value::is_object)
            .collect();
        let value = |key: &str| blocks.iter().map(|block| &block[key]).find(|value| !value.is_null());
        let text = |key: &str| value(key).and_then(Value::as_str).filter(|text| !text.is_empty()).map(str::to_owned);

        let default = || ProfileKey {
            index: value("SESSION_INDEX")
                .map(|index| index.as_str().map_or_else(|| index.to_string(), str::to_owned))
                .unwrap_or_else(|| "0".into()),
            page: text("DELEGATED_SESSION_ID"),
        };
        let chosen = identity.as_ref().and_then(|identity| identity.profile.clone());
        let config = Self {
            identity,
            client_version: text("INNERTUBE_CLIENT_VERSION").unwrap_or_default(),
            visitor_data: text("VISITOR_DATA").unwrap_or_default(),
            language: text("HL").unwrap_or_else(|| "en".into()),
            region: text("GL").unwrap_or_else(|| "US".into()),
            is_signed_in: value("LOGGED_IN").and_then(Value::as_bool).unwrap_or(false),
            profile: chosen.unwrap_or_else(default),
        };
        ensure!(!config.client_version.is_empty(), "YouTube's page has no client settings");
        Ok(config)
    }
}

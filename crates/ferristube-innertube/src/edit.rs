use std::fmt;
use std::sync::Arc;

use anyhow::{Error, Result, ensure};
use ferristube_account::Identity;
use serde_json::Value;

use crate::api::YouTube;
use crate::config::Config;

// Why a change to someone's account didn't go through.
#[derive(Debug)]
pub enum EditFailure {
    // Nothing was changed.
    Refused(Error),
    // The answer got lost, so YouTube may have made the change.
    Unclear(Error),
}

impl EditFailure {
    fn read(error: Error) -> Self {
        let sent = error.chain().find_map(|cause| cause.downcast_ref::<reqwest::Error>());
        let is_unclear = sent.is_some_and(|error| {
            let is_refusal = error.status().is_some_and(|status| status.is_client_error());
            !is_refusal && !error.is_connect() && !error.is_builder()
        });
        if is_unclear { Self::Unclear(error) } else { Self::Refused(error) }
    }
}

impl fmt::Display for EditFailure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Refused(error) | Self::Unclear(error) => write!(f, "{error:#}"),
        }
    }
}

impl YouTube {
    // Like `config_in_their_language`, but the answers are in English, because dates are read from their words.
    pub(crate) async fn config_of(&self, who: &Identity) -> Result<Config> {
        let config = self.config_in_their_language(who).await?;
        Ok(Config { language: "en".into(), ..(*config).clone() })
    }

    // Settings that only work for `who`, so that switching accounts can't send a change to the wrong one.
    async fn config_in_their_language(&self, who: &Identity) -> Result<Arc<Config>> {
        let config = self.config().await?;
        let is_same = config.identity.as_ref() == Some(who) && self.account().has_session(who.session);
        ensure!(is_same, "someone else is signed in now");
        Ok(config)
    }

    pub(crate) async fn edit(&self, who: &Identity, endpoint: &str, body: Value) -> Result<Value, EditFailure> {
        // The answer can have a reason or a comment in it, which the person reads.
        let config = self.config_in_their_language(who).await.map_err(EditFailure::Refused)?;
        self.web_as(&config, endpoint, body).await.map_err(EditFailure::read)
    }
}

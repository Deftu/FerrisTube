use std::time::Duration;

use anyhow::{Result, ensure};
use reqwest::StatusCode;

use crate::api::YouTube;
use crate::own_host::own_address;

// Downloads wait for their pictures one after the other, so a connection that has died can't take longer.
const TIMEOUT: Duration = Duration::from_secs(20);

impl YouTube {
    // A file of at most this many bytes. Nothing if there is none at this address, or if it isn't YouTube's.
    pub async fn picture(&self, address: &str, max_size: usize) -> Result<Option<Vec<u8>>> {
        let Some(url) = own_address(address) else { return Ok(None) };
        let mut response = self.client().get(url).timeout(TIMEOUT).send().await?;
        if matches!(response.status(), StatusCode::NOT_FOUND | StatusCode::GONE) {
            return Ok(None);
        }
        response.error_for_status_ref()?;
        let mut picture = Vec::new();
        while let Some(part) = response.chunk().await? {
            ensure!(picture.len() + part.len() <= max_size, "the picture is too large");
            picture.extend_from_slice(&part);
        }
        Ok(Some(picture))
    }
}

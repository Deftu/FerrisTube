use anyhow::{Result, ensure};
use reqwest::Response;

// Reads an answer that may not be longer than this.
pub async fn read(mut response: Response, most: usize) -> Result<Vec<u8>> {
    let mut body = Vec::new();
    while let Some(part) = response.chunk().await.map_err(reqwest::Error::without_url)? {
        ensure!(body.len() + part.len() <= most, "the answer is too long");
        body.extend_from_slice(&part);
    }
    Ok(body)
}

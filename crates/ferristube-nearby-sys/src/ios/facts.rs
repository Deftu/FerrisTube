use std::collections::HashMap;

use anyhow::{Context, Result};

// Each one has its length in front of it, in one byte.
pub fn write(facts: &[(&'static str, String)]) -> Result<Vec<u8>> {
    let mut written = Vec::new();
    for (key, value) in facts {
        let length = u8::try_from(key.len() + 1 + value.len()).context("a part of the notice is too long")?;
        written.push(length);
        written.extend_from_slice(key.as_bytes());
        written.push(b'=');
        written.extend_from_slice(value.as_bytes());
    }
    Ok(written)
}

// Anyone on the network can have written them.
pub fn read(mut written: &[u8]) -> HashMap<String, String> {
    let mut facts = HashMap::new();
    while let Some((length, rest)) = written.split_first() {
        let Some((fact, rest)) = rest.split_at_checked((*length).into()) else { break };
        written = rest;
        let fact = String::from_utf8_lossy(fact);
        if let Some((key, value)) = fact.split_once('=') {
            // The first one counts.
            facts.entry(key.to_owned()).or_insert_with(|| value.to_owned());
        }
    }
    facts
}

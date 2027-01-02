use std::collections::BTreeMap;
use std::fmt::{Formatter, Result as FmtResult};
use std::fs::read_to_string;
use std::marker::PhantomData;
use std::path::Path;

use anyhow::{Context, Result, ensure};
use serde::de::{Error, MapAccess, Visitor};
use serde::{Deserialize, Deserializer};

// One JSON object without others inside. Two agents or translators who add texts at once only get in each other's way
// if they write in the same place, so the names have to be in order.
pub struct Flat<T>(pub BTreeMap<String, T>);

impl<T> Default for Flat<T> {
    fn default() -> Self {
        Self(BTreeMap::new())
    }
}

impl<T: for<'de> Deserialize<'de>> Flat<T> {
    pub fn read(text: &str) -> Result<Self> {
        let Rows(rows) = serde_json::from_str(text)?;
        for pair in rows.windows(2) {
            let (before, after) = (&pair[0].0, &pair[1].0);
            ensure!(before != after, "`{after}` is there twice");
            ensure!(before < after, "`{after}` belongs before `{before}`, as the names are in order");
        }
        Ok(Self(rows.into_iter().collect()))
    }

    pub fn read_file(path: &Path) -> Result<Self> {
        if !path.exists() {
            return Ok(Self::default());
        }
        let text = read_to_string(path).with_context(|| format!("reading {}", path.display()))?;
        Self::read(&text).with_context(|| format!("reading {}", path.display()))
    }
}

struct Rows<T>(Vec<(String, T)>);

impl<'de, T: Deserialize<'de>> Deserialize<'de> for Rows<T> {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserializer.deserialize_map(RowsVisitor(PhantomData))
    }
}

struct RowsVisitor<T>(PhantomData<T>);

impl<'de, T: Deserialize<'de>> Visitor<'de> for RowsVisitor<T> {
    type Value = Rows<T>;

    fn expecting(&self, formatter: &mut Formatter<'_>) -> FmtResult {
        formatter.write_str("names with their texts")
    }

    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Self::Value, A::Error> {
        let mut rows = Vec::new();
        while let Some(name) = map.next_key::<String>()? {
            let value = map.next_value().map_err(|error| A::Error::custom(format!("`{name}`: {error}")))?;
            rows.push((name, value));
        }
        Ok(Rows(rows))
    }
}

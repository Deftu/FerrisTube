use std::cmp::Ordering;
use std::collections::HashMap;

use semver::Version;
use serde::Deserialize;
use serde_json::{Value, from_slice, from_value};

use crate::kind::Kind;
use crate::package::Package;
use crate::problem::Problem;

const LONGEST_NAME: usize = 120;
const LARGEST_PACKAGE: u64 = 2 << 30;
// With it, no name means something else to a system, such as `con` on Windows.
pub const NAME_START: &str = "FerrisTube-";

// Fields and packages that this version doesn't know are left out, so that the list can grow.
#[derive(Deserialize)]
pub struct List {
    pub version: Version,
    packages: HashMap<String, Value>,
}

#[derive(Deserialize)]
struct Entry {
    file: String,
    size: u64,
    sha256: String,
    // The oldest system that it runs on.
    system: Option<String>,
}

pub enum Fit {
    Package(Package),
    SystemTooOld { needed: String },
    Missing,
}

impl List {
    pub fn read(bytes: &[u8]) -> Result<Self, Problem> {
        from_slice(bytes).map_err(|error| Problem::unreadable(format!("the list of packages: {error}")))
    }

    pub fn find(mut self, kind: Kind, system: &str) -> Result<Fit, Problem> {
        let key = kind.key();
        let Some(entry) = self.packages.remove(key) else { return Ok(Fit::Missing) };
        let wrong = |what: &str| Problem::unreadable(format!("{key} in the list of packages: {what}"));
        let entry: Entry = from_value(entry).map_err(|error| wrong(&error.to_string()))?;
        if !is_plain_name(&entry.file) {
            return Err(wrong("not a plain name"));
        }
        if entry.size == 0 || entry.size > LARGEST_PACKAGE {
            return Err(wrong("the size can't be right"));
        }
        let sha256 = read_hash(&entry.sha256).ok_or_else(|| wrong("not a hash"))?;
        if let Some(needed) = entry.system {
            let oldest = numbers(&needed).ok_or_else(|| wrong("not a system's version"))?;
            match numbers(system) {
                Some(ours) if compare(&ours, &oldest).is_lt() => return Ok(Fit::SystemTooOld { needed }),
                Some(_) => {}
                None => log::warn!("can't tell whether an update runs on system {system:?}"),
            }
        }
        Ok(Fit::Package(Package { file: entry.file, size: entry.size, sha256 }))
    }
}

fn is_plain_name(name: &str) -> bool {
    name.len() <= LONGEST_NAME
        && name.starts_with(NAME_START)
        && !name.ends_with('.')
        && name.bytes().all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b'-'))
}

fn read_hash(text: &str) -> Option<[u8; 32]> {
    if text.len() != 64 || !text.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    let mut hash = [0; 32];
    for (index, byte) in hash.iter_mut().enumerate() {
        *byte = u8::from_str_radix(text.get(index * 2..index * 2 + 2)?, 16).ok()?;
    }
    Some(hash)
}

fn numbers(version: &str) -> Option<Vec<u32>> {
    version.split('.').map(|part| part.parse().ok()).collect()
}

fn compare(a: &[u32], b: &[u32]) -> Ordering {
    let part = |version: &[u32], index| version.get(index).copied().unwrap_or(0);
    (0..a.len().max(b.len()))
        .map(|index| part(a, index).cmp(&part(b, index)))
        .find(|order| order.is_ne())
        .unwrap_or(Ordering::Equal)
}

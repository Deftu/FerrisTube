use std::fs::write;
use std::path::Path;

use anyhow::{Context, Result};

// Puts a small file beside a package: what kind it is, what it's called and the oldest system that it runs on. A release
// makes its list of packages from these, so names are only chosen here in the packager.
pub fn write_description(package: &Path, kind: &str, oldest_system: Option<&str>) -> Result<()> {
    let name = package.file_name().unwrap_or_default().to_string_lossy();
    let system = oldest_system.map(|system| format!(r#", "system": "{system}""#)).unwrap_or_default();
    let path = package.with_file_name(format!("{kind}.json"));
    write(&path, format!("{{\"{kind}\": {{\"file\": \"{name}\"{system}}}}}\n"))
        .with_context(|| format!("writing {}", path.display()))
}

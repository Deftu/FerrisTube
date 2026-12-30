mod reference;
mod snippets;

use std::env::args;
use std::fs::{read_dir, read_to_string, write};
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};

const WIT: &str = "crates/ferristube-wasm/wit/extension.wit";
// Whoever copies the template needs the interface with it.
const COPY: &str = "examples/extensions/template/wit/extension.wit";
const PAGES: &str = "docs/src";
const REFERENCE: &str = "docs/src/reference.md";

fn main() -> Result<()> {
    let is_check = match &*args().skip(1).collect::<Vec<_>>() {
        [] => false,
        [flag] if flag == "--check" => true,
        _ => bail!("Use it without anything to write the files, or with --check to compare them"),
    };
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).ancestors().nth(3).context("this isn't in the repository")?;

    let mut files =
        vec![(root.join(COPY), text(&root.join(WIT))?), (root.join(REFERENCE), reference::page(&root.join(WIT))?)];
    for page in read_dir(root.join(PAGES))? {
        let page = page?.path();
        if page.extension().is_some_and(|extension| extension == "md") && page != root.join(REFERENCE) {
            let filled = snippets::fill(&text(&page)?, root).with_context(|| format!("in {}", page.display()))?;
            files.push((page, filled));
        }
    }

    let old: Vec<PathBuf> = files
        .iter()
        .filter(|(path, new)| text(path).ok().as_ref() != Some(new))
        .map(|(path, _)| path.clone())
        .collect();
    if is_check && !old.is_empty() {
        old.iter().for_each(|path| eprintln!("{} is out of date", path.display()));
        bail!("Run \"cargo run -p ferristube-docs\" in examples/extensions");
    }
    for (path, new) in files.iter().filter(|(path, _)| old.contains(path)) {
        write(path, new)?;
        println!("{}", path.display());
    }
    Ok(())
}

// Git can give the files Windows' line ends.
fn text(path: &Path) -> Result<String> {
    Ok(read_to_string(path).with_context(|| format!("reading {}", path.display()))?.replace("\r\n", "\n"))
}

use std::path::Path;

use anyhow::{Context, Result, bail, ensure};

use crate::text;

// In front of a block of code that comes from a file. After the path it can name the first line and the last.
const MARK: &str = "<!-- from ";
const END: &str = " -->";
const FENCE: &str = "```";

// Puts what the files say now into the blocks after each mark.
pub fn fill(page: &str, root: &Path) -> Result<String> {
    let mut filled = String::with_capacity(page.len());
    let mut lines = page.lines();
    while let Some(line) = lines.next() {
        push(&mut filled, line);
        let Some(source) = line.strip_prefix(MARK).and_then(|line| line.strip_suffix(END)) else { continue };
        let open = lines.next().filter(|line| line.starts_with(FENCE));
        push(&mut filled, open.with_context(|| format!("{source} needs a block of code after it"))?);
        ensure!(lines.any(|line| line == FENCE), "the block of {source} has no end");
        filled.push_str(&snippet(source, root)?);
        push(&mut filled, FENCE);
    }
    Ok(filled)
}

fn snippet(source: &str, root: &Path) -> Result<String> {
    let mut parts = source.split(" | ");
    let file = text(&root.join(parts.next().unwrap_or_default()))?;
    let Some(first) = parts.next() else { return Ok(file) };
    let last = parts.next().unwrap_or(first);
    let mut lines = file.lines().skip_while(|line| *line != first);
    let mut found = String::new();
    push(&mut found, lines.next().with_context(|| format!("there is no line {first:?}"))?);
    if first == last {
        return Ok(found);
    }
    for line in lines {
        push(&mut found, line);
        if line == last {
            return Ok(found);
        }
    }
    bail!("there is no line {last:?} after {first:?}")
}

fn push(text: &mut String, line: &str) {
    text.push_str(line);
    text.push('\n');
}

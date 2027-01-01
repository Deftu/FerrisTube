use std::fs::read;
use std::io::Result;
use std::path::{Path, PathBuf};
use std::time::Duration;

use jiff::Timestamp;

use crate::clean::clean;
use crate::files::starts;
use crate::logger::flush;

const PATIENCE: Duration = Duration::from_secs(2);
// Of a log that isn't ours, the end of it.
const LONGEST: usize = 500_000;

// Everything that helps to find a fault, as one text that the person can read before they send it. `others` are logs of a
// setup or an updater, which may be missing. Blocks.
pub fn report(folder: &Path, version: &str, others: &[PathBuf]) -> Result<String> {
    flush(PATIENCE);
    let mut text = format!(
        "Report of FerrisTube {version}, saved {:.0}\n\n\
         This file has the logs of the last times that FerrisTube was open, the newest first.\n\
         It leaves out accounts, passwords, searches, titles and comments. Read through it before you send it.\n",
        Timestamp::now()
    );
    for start in starts(folder) {
        for part in start.parts() {
            push(&mut text, part, &String::from_utf8_lossy(&read(part)?));
        }
    }
    for other in others {
        let Ok(bytes) = read(other) else { continue };
        let end = String::from_utf8_lossy(&bytes[bytes.len().saturating_sub(LONGEST)..]).into_owned();
        let lines: Vec<_> = end.lines().map(clean).collect();
        push(&mut text, other, &lines.join("\n"));
    }
    Ok(text)
}

fn push(text: &mut String, path: &Path, content: &str) {
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    text.push_str(&format!("\n\n-------- {name} --------\n\n{}\n", content.trim_end()));
}

use std::borrow::Cow;
use std::fs::read;
use std::io::Result;
use std::path::{Path, PathBuf};
use std::time::Duration;

use jiff::Timestamp;

use crate::clean::{clean, without_ids};
use crate::files::{is_marked, starts};
use crate::logger::flush;

const PATIENCE: Duration = Duration::from_secs(2);
// Of a log that isn't ours, the end of it.
const LONGEST: usize = 500_000;

// Everything that helps to find a fault, as one text that the person can read before they send it. `others` are logs of a
// setup or an updater, which may be missing. Without `keeps_ids`, nobody can look up the videos from "Detailed logging".
// Blocks.
pub fn report(folder: &Path, version: &str, others: &[PathBuf], keeps_ids: bool) -> Result<String> {
    flush(PATIENCE);
    let (mut logs, mut has_details) = (String::new(), false);
    for start in starts(folder) {
        for part in start.parts() {
            let bytes = read(part)?;
            let content = String::from_utf8_lossy(&bytes);
            let has_ids = is_marked(&content);
            has_details |= has_ids;
            let content = if has_ids && !keeps_ids { Cow::Owned(without_ids(&content)) } else { content };
            push(&mut logs, part, &content);
        }
    }
    for other in others {
        let Ok(bytes) = read(other) else { continue };
        let end = String::from_utf8_lossy(&bytes[bytes.len().saturating_sub(LONGEST)..]).into_owned();
        let lines: Vec<_> = end.lines().map(clean).collect();
        push(&mut logs, other, &lines.join("\n"));
    }
    let details = match (has_details, keeps_ids) {
        (false, _) => "",
        (true, true) => {
            "\n\"Detailed logging\" was on for a while, so it has the IDs of videos and channels you opened then. Anyone can \
             look those up.\n"
        }
        (true, false) => {
            "\n\"Detailed logging\" was on for a while. The IDs of videos and channels you opened then are left out.\n"
        }
    };
    Ok(format!(
        "Report of FerrisTube {version}, saved {:.0}\n\n\
         This file has the logs of the last times that FerrisTube was open, the newest first.\n\
         It leaves out accounts, passwords, searches, titles and comments. Read through it before you send it.\n\
         {details}{logs}",
        Timestamp::now()
    ))
}

fn push(text: &mut String, path: &Path, content: &str) {
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    text.push_str(&format!("\n\n-------- {name} --------\n\n{}\n", content.trim_end()));
}

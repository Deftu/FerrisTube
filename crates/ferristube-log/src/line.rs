use std::borrow::Cow;
use std::fmt::{Arguments, Result, Write};
use std::time::SystemTime;

use log::{Level, Record};

use crate::logger::is_detailed;

// Nobody reads more of one.
const LONGEST: usize = 8 << 10;

// What the thread that logs leaves for the writer.
pub struct Line {
    pub at: SystemTime,
    pub level: Level,
    pub target: Cow<'static, str>,
    pub text: String,
    // "Detailed logging" was on, so it may have the ID of a video.
    pub is_detailed: bool,
}

impl Line {
    pub fn new(record: &Record<'_>) -> Self {
        let target = match record.module_path_static() {
            Some(module) if module == record.target() => Cow::Borrowed(module),
            _ => Cow::Owned(record.target().to_owned()),
        };
        // Asked first, as it can end in between.
        let is_detailed = is_detailed();
        Self { at: SystemTime::now(), level: record.level(), target, text: text(*record.args()), is_detailed }
    }

    // `ferristube_player::video` is `player::video`.
    pub fn part(&self) -> &str {
        match self.target.strip_prefix("ferristube") {
            Some(rest) => rest.strip_prefix(['_', ':']).map_or("app", |rest| rest.trim_start_matches(':')),
            None => &self.target,
        }
    }
}

fn text(arguments: Arguments<'_>) -> String {
    if let Some(text) = arguments.as_str() {
        return text.to_owned();
    }
    let mut short = Short { text: String::new(), is_cut: false };
    // An error comes from a value that can't be written. What came before it is worth keeping.
    let _ = short.write_fmt(arguments);
    if short.is_cut {
        short.text.push_str(" ...");
    }
    short.text
}

struct Short {
    text: String,
    is_cut: bool,
}

impl Write for Short {
    fn write_str(&mut self, more: &str) -> Result {
        if self.is_cut {
            return Ok(());
        }
        let room = LONGEST - self.text.len();
        self.is_cut = more.len() > room;
        self.text.push_str(&more[..more.floor_char_boundary(room)]);
        Ok(())
    }
}

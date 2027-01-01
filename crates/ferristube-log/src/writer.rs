use std::mem::take;
use std::path::PathBuf;
use std::sync::atomic::Ordering;
use std::sync::mpsc::{Receiver, RecvTimeoutError, SyncSender};
use std::time::SystemTime;

use ferristube_log_sys::{let_go, machine, package};
use jiff::tz::TimeZone;
use jiff::{Timestamp, ZonedDateTime};
use log::Level;

use crate::clean::clean;
use crate::files::{Files, Start, forget_old, has_details, head, starts};
use crate::line::Line;
use crate::logger::{HAS_DETAILS, MISSED, Message, follow_level, is_detailed};
use crate::past::{ENDED, look_back};
use crate::repeats::{Repeated, Repeats};

// As much as goes to the disk at once.
const BATCH: usize = 64 << 10;

// The only one who touches the files while the app runs.
pub struct Writer {
    files: Files,
    zone: TimeZone,
    repeats: Repeats,
    text: String,
    lines: u32,
    was_detailed: bool,
    // Of the lines that wait here.
    has_details: bool,
    // Until they were looked through.
    before: Vec<Start>,
}

impl Writer {
    pub fn new(folder: PathBuf, version: &str) -> Self {
        let now = ZonedDateTime::now();
        let mut head = head(version, &package(), &now);
        for (name, value) in machine() {
            head.push_str(&format!("{name}: {value}\n"));
        }
        let mut before = starts(&folder);
        forget_old(&mut before);
        if let Some(last) = look_back(&before).filter(|last| last != version) {
            head.push_str(&format!("The first start after {last}\n"));
        }
        head.push('\n');
        Self {
            files: Files::new(folder, head, &now),
            zone: now.time_zone().clone(),
            repeats: Repeats::default(),
            text: String::new(),
            lines: 0,
            was_detailed: false,
            has_details: false,
            before,
        }
    }

    pub fn run(mut self, messages: &Receiver<Message>) {
        loop {
            let message = match self.repeats.due() {
                Some(due) => messages.recv_timeout(due),
                None => messages.recv().map_err(|_| RecvTimeoutError::Disconnected),
            };
            let mut next = match message {
                Ok(message) => Some(message),
                Err(RecvTimeoutError::Timeout) => None,
                Err(RecvTimeoutError::Disconnected) => return,
            };
            self.sum_up(false);
            while let Some(message) = next {
                match message {
                    Message::Line(line) => self.take(&line),
                    Message::Mark(text) => {
                        self.text.push_str(&text);
                        self.lines += 1;
                    }
                    Message::Flush(answer) => {
                        self.write();
                        let _ = answer.try_send(());
                    }
                    Message::Close(answer) => return self.close(&answer),
                }
                if self.text.len() > BATCH {
                    self.write();
                }
                next = messages.try_recv().ok();
            }
            self.write();
            if self.before.drain(..).any(|start| start.parts().any(has_details)) {
                HAS_DETAILS.store(true, Ordering::Relaxed);
            }
        }
    }

    fn take(&mut self, line: &Line) {
        let is_detailed = is_detailed();
        if self.was_detailed && !is_detailed {
            follow_level();
        }
        self.was_detailed = is_detailed;
        self.has_details |= is_detailed || line.is_detailed;
        let missed = MISSED.swap(0, Ordering::Relaxed);
        if missed > 0 {
            self.push(
                line.at,
                Level::Warn,
                "log",
                &format!("{missed} lines are missing here, as too many came at once"),
            );
        }
        let (part, text) = (line.part(), clean(&line.text));
        if self.repeats.is_known(line.level, part, &text) {
            return;
        }
        if let Some(oldest) = self.repeats.remember(line.level, part, &text) {
            self.tell(&oldest);
        }
        self.push(line.at, line.level, part, &text);
    }

    fn sum_up(&mut self, all: bool) {
        for repeated in self.repeats.take(all) {
            self.tell(&repeated);
        }
    }

    fn tell(&mut self, Repeated { level, part, text }: &Repeated) {
        self.push(SystemTime::now(), *level, part, text);
    }

    fn push(&mut self, at: SystemTime, level: Level, part: &str, text: &str) {
        let at = Timestamp::try_from(at).unwrap_or_default().to_zoned_datetime(self.zone.clone());
        self.text.push_str(&format!("{} {level:<5} {part}  ", at.strftime("%Y-%m-%d %H:%M:%S%.3f %:z")));
        indent(&mut self.text, text);
        self.text.push('\n');
        self.lines += 1;
    }

    fn write(&mut self) {
        if !self.text.is_empty() {
            self.files.write(&self.text, self.lines, take(&mut self.has_details));
            self.text.clear();
            self.lines = 0;
        }
    }

    fn close(mut self, answer: &SyncSender<()>) {
        self.sum_up(true);
        self.text.push_str(ENDED);
        self.text.push('\n');
        self.write();
        let_go();
        drop(self);
        let _ = answer.try_send(());
    }
}

// Only the log itself writes at the start of a line, so nothing that is logged can look like a crash or an end.
pub fn indent(to: &mut String, text: &str) {
    for letter in text.trim_end().chars() {
        match letter {
            '\n' => to.push_str("\n    "),
            '\t' => to.push(' '),
            letter if letter.is_control() || is_trick(letter) => {}
            letter => to.push(letter),
        }
    }
}

// Shown as a new line by some editors, or turns the order of what comes next around.
fn is_trick(letter: char) -> bool {
    matches!(letter, '\u{200B}'..='\u{200F}' | '\u{2028}'..='\u{202E}' | '\u{2060}'..='\u{2069}' | '\u{FEFF}')
}

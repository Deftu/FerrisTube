use std::io::{BufRead, BufReader, PipeReader, Write, pipe};
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::mpsc::channel;
use std::thread;
use std::time::Duration;

use anyhow::{Context, Result};
use serde_json::{Value, from_slice, json};

use super::process::{pass_pipes, program_file};

const PATIENCE: Duration = Duration::from_secs(20);

// Starts the browser, asks it one thing over a pipe that nobody else can reach, and ends it.
pub fn ask(program: &Path, arguments: Vec<String>, page: &str, method: &str) -> Result<Value> {
    let (their_input, mut questions) = pipe()?;
    let (answers, their_output) = pipe()?;
    let mut browser = Command::new(program_file(program)?);
    browser.args(arguments).arg("--remote-debugging-pipe");
    pass_pipes(&mut browser, &their_input, &their_output)?;
    browser.arg(page).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    let mut browser = browser.spawn().context("starting the browser to read its cookies")?;
    // Or the answers would never end.
    drop((their_input, their_output));

    let question = json!({ "id": 1, "method": method });
    let asked = write!(questions, "{question}\0").and_then(|()| questions.flush());
    let (sender, answer) = channel();
    thread::spawn(move || sender.send(read_answer(answers)));
    let answer = asked.context("asking the browser").and_then(|()| {
        answer.recv_timeout(PATIENCE).ok().flatten().context("the browser didn't say which cookies it has")
    });
    let _ = browser.kill();
    let _ = browser.wait();
    answer
}

fn read_answer(answers: PipeReader) -> Option<Value> {
    let mut answers = BufReader::new(answers);
    let mut message = Vec::new();
    loop {
        message.clear();
        if answers.read_until(0, &mut message).ok()? == 0 {
            return None;
        }
        let mut message: Value = from_slice(message.strip_suffix(&[0])?).ok()?;
        // Everything else is news.
        if message["id"] == 1 {
            return Some(message["result"].take());
        }
    }
}

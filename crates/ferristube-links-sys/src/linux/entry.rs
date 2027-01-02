use std::path::Path;

use anyhow::{Context, Result};

// The start of the `Exec` line for links. `xdg-mime` takes the first word for the program with its quotes, finds nothing
// by that name and passes the app over, so a path that needs quotes goes to `env`.
pub fn launcher(program: &Path) -> Result<String> {
    let path = program.to_str().context("the program's path isn't text")?;
    if path.chars().all(|letter| letter.is_alphanumeric() || "/._-+".contains(letter)) {
        return Ok(path.to_owned());
    }
    let quoted = quoted(program)?;
    // It would take the path for a variable.
    Ok(if path.contains('=') { quoted } else { format!("env {quoted}") })
}

// A program's path for the `Exec` line of a desktop file: first the quotes of the command, then the escapes of the file
// around it.
pub fn quoted(program: &Path) -> Result<String> {
    let program = program.to_str().context("the program's path isn't text")?;
    let mut quoted = String::with_capacity(program.len() + 2);
    quoted.push('"');
    for letter in program.chars() {
        match letter {
            '"' | '`' | '$' => quoted.extend(["\\\\", letter.encode_utf8(&mut [0; 4])]),
            '\\' => quoted.push_str("\\\\\\\\"),
            '%' => quoted.push_str("%%"),
            _ => quoted.push(letter),
        }
    }
    quoted.push('"');
    Ok(quoted)
}

// A value from the main part of a desktop file. The parts after it are for other actions.
pub fn value<'a>(file: &'a str, key: &str) -> Option<&'a str> {
    let main = file.lines().map(str::trim).skip_while(|line| *line != "[Desktop Entry]").skip(1);
    main.take_while(|line| !line.starts_with('['))
        .filter_map(|line| line.split_once('='))
        .find(|(name, _)| name.trim_end() == key)
        .map(|(_, value)| value.trim_start())
}

// The program and its arguments for a link. Undoes the escapes of the file, and then the quotes of the command.
pub fn command(exec: &str, link: &str) -> Option<Vec<String>> {
    let mut plain = String::with_capacity(exec.len());
    let mut letters = exec.chars();
    while let Some(letter) = letters.next() {
        if letter != '\\' {
            plain.push(letter);
            continue;
        }
        match letters.next()? {
            's' => plain.push(' '),
            'n' => plain.push('\n'),
            't' => plain.push('\t'),
            'r' => plain.push('\r'),
            '\\' => plain.push('\\'),
            other => plain.extend(['\\', other]),
        }
    }

    let mut words = Vec::new();
    let mut takes_link = false;
    let mut letters = plain.chars().peekable();
    while let Some(&first) = letters.peek() {
        if first.is_whitespace() {
            letters.next();
            continue;
        }
        let (mut word, mut is_quoted, mut is_dropped) = (String::new(), false, false);
        while let Some(letter) = letters.next_if(|letter| is_quoted || !letter.is_whitespace()) {
            match letter {
                '"' => is_quoted = !is_quoted,
                '\\' if is_quoted => word.push(letters.next()?),
                '%' => match letters.next()? {
                    '%' => word.push('%'),
                    'u' | 'U' | 'f' | 'F' => {
                        word.push_str(link);
                        takes_link = true;
                    }
                    // The icon, the name and the file's own place, which programs start without too.
                    _ => is_dropped = word.is_empty(),
                },
                _ => word.push(letter),
            }
        }
        if is_quoted {
            return None;
        }
        if !is_dropped || !word.is_empty() {
            words.push(word);
        }
    }
    if !takes_link {
        words.push(link.to_owned());
    }
    Some(words).filter(|words| words.len() > 1 && !words[0].is_empty())
}

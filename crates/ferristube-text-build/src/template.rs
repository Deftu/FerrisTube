#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Part {
    Words(String),
    // `{name}`
    Place(String),
    // `<name>` and `</name>` around the words of a link.
    Open(String),
    Close(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Template(pub Vec<Part>);

impl Template {
    pub fn read(text: &str) -> Result<Self, String> {
        let mut parts = Vec::new();
        let mut rest = text;
        while let Some(at) = rest.find(['{', '}', '<']) {
            if at > 0 {
                parts.push(Part::Words(rest[..at].to_owned()));
            }
            let (sign, end) = match rest.as_bytes()[at] {
                b'{' => ("{", '}'),
                b'<' => ("<", '>'),
                _ => return Err("`}` without a `{` before it".to_owned()),
            };
            let inside = &rest[at + 1..];
            let length = inside.find(end).ok_or_else(|| format!("`{sign}` is never closed"))?;
            let name = &inside[..length];
            let bare = if sign == "<" { name.strip_prefix('/').unwrap_or(name) } else { name };
            if !is_name(bare) {
                return Err(format!("`{sign}{name}{end}` isn't the name of a place or a link"));
            }
            let bare = bare.to_owned();
            parts.push(match sign {
                "{" => Part::Place(bare),
                _ if name.starts_with('/') => Part::Close(bare),
                _ => Part::Open(bare),
            });
            rest = &inside[length + 1..];
        }
        if !rest.is_empty() {
            parts.push(Part::Words(rest.to_owned()));
        }
        let template = Self(parts);
        template.check_links()?;
        Ok(template)
    }

    fn check_links(&self) -> Result<(), String> {
        let mut open: Option<(&String, bool)> = None;
        for part in &self.0 {
            match (part, &mut open) {
                (Part::Open(name), None) => open = Some((name, false)),
                (Part::Open(name), Some((before, _))) => return Err(format!("<{name}> is inside of <{before}>")),
                (Part::Close(name), Some((before, has_words))) if name == *before => {
                    if !*has_words {
                        return Err(format!("<{name}> has no words"));
                    }
                    open = None;
                }
                (Part::Close(name), _) => return Err(format!("</{name}> closes nothing")),
                (Part::Words(words), Some((_, has_words))) => *has_words |= !words.trim().is_empty(),
                (Part::Place(_), Some((_, has_words))) => *has_words = true,
                _ => {}
            }
        }
        open.map_or(Ok(()), |(name, _)| Err(format!("<{name}> is never closed")))
    }

    pub fn places(&self) -> impl Iterator<Item = &String> {
        self.0.iter().filter_map(|part| if let Part::Place(name) = part { Some(name) } else { None })
    }

    pub fn links(&self) -> impl Iterator<Item = &String> {
        self.0.iter().filter_map(|part| if let Part::Open(name) = part { Some(name) } else { None })
    }

    // Only what the translator has written, with a space for everything else.
    pub fn words(&self) -> String {
        let words = self.0.iter().map(|part| if let Part::Words(words) = part { words.as_str() } else { " " });
        words.collect()
    }

    // The same, as it reads for somebody who sees it: a link doesn't divide a word.
    pub fn seen(&self) -> String {
        let words = self.0.iter().map(|part| match part {
            Part::Words(words) => words.as_str(),
            Part::Place(_) => " ",
            Part::Open(_) | Part::Close(_) => "",
        });
        words.collect()
    }
}

pub fn is_name(name: &str) -> bool {
    name.starts_with(|first: char| first.is_ascii_lowercase())
        && name.bytes().all(|sign| sign.is_ascii_lowercase() || sign.is_ascii_digit() || sign == b'_')
}

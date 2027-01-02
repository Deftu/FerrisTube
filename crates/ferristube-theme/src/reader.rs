use std::ops::RangeInclusive;

use crate::color::Color;
use crate::fault::{Faults, Problem, Wanted, quoted};
use crate::palette::{GROUPS, Palette};
use crate::tree::{Node, Value};

// A corner as round as it can be.
pub const FULL: f32 = 9999.0;

const LONGEST_NAME: usize = 40;

// Takes the values out of a tree one by one, and remembers where it is for its faults. What's wrong becomes the
// type's default, because nobody gets to see a look with faults.
pub(crate) struct Reader<'f, 'a> {
    faults: &'f mut Faults,
    // Every name that a colour can have, with its value as written.
    names: &'a Node,
    palette: Option<&'a Palette>,
    // For hovering and pressing.
    states: (f32, f32),
    // The ones that were worked out already.
    colors: Vec<(&'static str, Color)>,
    path: Vec<&'a str>,
    // Of the steps in `path`.
    lines: Vec<u32>,
}

// A colour as it's written in a file.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Ink<'a> {
    Code(Color),
    Tone(usize, u8),
    Name(&'a str),
}

impl<'a> Ink<'a> {
    // With its share, from 0 to 1.
    pub fn parse(text: &'a str) -> Option<(Self, f32)> {
        let (ink, share) = match text.split_once(' ') {
            Some((ink, share)) => {
                let digits = share.strip_suffix('%')?;
                let is_number = digits.len() <= 5 && digits.bytes().all(|byte| byte.is_ascii_digit() || byte == b'.');
                let share = digits.parse::<f32>().ok().filter(|share| is_number && *share <= 100.0)?;
                (ink, share / 100.0)
            }
            None => (text, 1.0),
        };
        if ink.starts_with('#') {
            return Color::parse(ink).map(|color| (Self::Code(color), share));
        }
        let tone = ink.rsplit_once('-').and_then(|(group, tone)| {
            let group = GROUPS.iter().position(|known| *known == group)?;
            let is_number = tone.bytes().all(|byte| byte.is_ascii_digit());
            tone.parse::<u8>().ok().filter(|tone| is_number && *tone <= 100).map(|tone| Self::Tone(group, tone))
        });
        Some((tone.unwrap_or(Self::Name(ink)), share))
    }
}

pub(crate) struct Origin<'a> {
    pub name: String,
    pub line: u32,
    pub ink: Option<(Ink<'a>, f32)>,
}

impl<'f, 'a> Reader<'f, 'a> {
    pub fn new(names: &'a Node, palette: Option<&'a Palette>, faults: &'f mut Faults) -> Self {
        Self { faults, names, palette, states: (0.0, 0.0), colors: Vec::new(), path: Vec::new(), lines: Vec::new() }
    }

    pub fn learn_colors(&mut self, colors: Vec<(&'static str, Color)>) {
        self.colors = colors;
    }

    pub fn learn_states(&mut self, hover: f32, press: f32) {
        self.states = (hover, press);
    }

    pub fn state_shares(&self) -> (f32, f32) {
        self.states
    }

    pub fn place(&self) -> String {
        self.path.join(".")
    }

    pub fn wanted(&mut self, node: &Node, what: Wanted) {
        if !matches!(node.value, Value::Broken) {
            let place = self.place();
            self.fault(node, Problem::Wanted { place, what });
        }
    }

    // A value of ours can become wrong beside one of theirs. Then it's about the group that they're both in.
    pub fn fault(&mut self, node: &Node, problem: Problem) {
        let lines = [node.line].into_iter().chain(self.lines.iter().rev().copied());
        if let Some(line) = lines.into_iter().find(|line| *line > 0) {
            self.faults.add(line, problem);
        }
    }

    pub fn enter<T>(&mut self, name: &'a str, node: &Node, read: impl FnOnce(&mut Self) -> T) -> T {
        self.path.push(name);
        self.lines.push(node.line);
        let value = read(self);
        self.path.pop();
        self.lines.pop();
        value
    }

    // Goes one step down. `name` is written with `_` in the code and with `-` in the file.
    pub fn field<T: Default>(
        &mut self,
        group: &'a Node,
        name: &'static str,
        read: impl FnOnce(&mut Self, &'a Node) -> T,
    ) -> T {
        let found = group.group().iter().find(|(known, _)| is_called(known, name));
        let Some((known, node)) = found else { return T::default() };
        self.enter(known, node, |reader| read(reader, node))
    }

    pub fn check_kind(&mut self, group: &Node) {
        if !matches!(group.value, Value::Group(_)) {
            self.wanted(group, Wanted::Group);
        }
    }

    pub fn check_names(&mut self, group: &Node, names: &[&'static str]) {
        self.check_kind(group);
        for (name, node) in group.group() {
            if !names.iter().any(|known| is_called(name, known)) {
                let problem = Problem::Unknown { name: quoted(name), place: self.place(), near: nearest(name, names) };
                self.fault(node, problem);
            }
        }
    }

    pub fn number(&mut self, node: &Node, range: &RangeInclusive<f64>) -> f32 {
        match node.value {
            Value::Number(number) if range.contains(&number) => number as f32,
            Value::Number(says) => {
                let (least, most) = (*range.start(), *range.end());
                let place = self.place();
                let is_ours = node.line == 0;
                self.fault(
                    node,
                    match is_ours {
                        true => Problem::Beside { place, least, most },
                        false => Problem::Range { place, least, most, says },
                    },
                );
                0.0
            }
            _ => {
                self.wanted(node, Wanted::Number);
                0.0
            }
        }
    }

    pub fn corner(&mut self, node: &Node, range: &RangeInclusive<f64>) -> f32 {
        match &node.value {
            Value::Text(text) if **text == *"full" => FULL,
            Value::Number(_) => self.number(node, range),
            _ => {
                self.wanted(node, Wanted::Corner);
                0.0
            }
        }
    }

    pub fn flag(&mut self, node: &Node) -> bool {
        match node.value {
            Value::Flag(flag) => flag,
            _ => {
                self.wanted(node, Wanted::Flag);
                false
            }
        }
    }

    // `null` is a colour that isn't there.
    pub fn color(&mut self, node: &Node) -> Color {
        match &node.value {
            Value::Text(text) => self.worked_out(text).unwrap_or_else(|problem| {
                self.fault(node, problem);
                Color::CLEAR
            }),
            Value::Null => Color::CLEAR,
            _ => {
                self.wanted(node, Wanted::Text);
                Color::CLEAR
            }
        }
    }

    // `null` leaves it to `states`.
    pub fn state_color(&mut self, node: &Node) -> Option<Color> {
        (!matches!(node.value, Value::Null)).then(|| self.color(node))
    }

    fn worked_out(&self, text: &str) -> Result<Color, Problem> {
        let unknown = || Problem::Color { says: quoted(text) };
        let (mut ink, mut share) = Ink::parse(text).ok_or_else(unknown)?;
        // One more step than there are names means that it goes round.
        for _ in 0..=self.names.group().len() {
            let name = match ink {
                Ink::Code(color) => return Ok(color.with_share(share)),
                Ink::Tone(group, tone) => {
                    let color = self.palette.ok_or(Problem::NoPalette)?.tone(group, tone);
                    return color.map(|color| color.with_share(share)).ok_or_else(unknown);
                }
                Ink::Name(name) => name,
            };
            if let Some((_, color)) = self.colors.iter().find(|(known, _)| is_called(name, known)) {
                return Ok(color.with_share(share));
            }
            let next = match self.names.get(name).map(|node| &node.value) {
                Some(Value::Text(next)) => next,
                // `null`, or something that its own line is a fault for.
                Some(_) => return Ok(Color::CLEAR),
                None => return Err(unknown()),
            };
            let Some((below, below_share)) = Ink::parse(next) else { return Ok(Color::CLEAR) };
            (ink, share) = (below, share * below_share);
        }
        Err(Problem::Circle { name: quoted(text) })
    }

    // The name, line and value behind a colour that only repeats another one.
    pub fn origin(&self, name: &str, node: &'a Node) -> Origin<'a> {
        let mut origin = Origin { name: name.to_owned(), line: node.line, ink: None };
        let mut next = node;
        for _ in 0..=self.names.group().len() {
            origin.ink = next.text().and_then(Ink::parse);
            let Some((Ink::Name(name), 1.0)) = origin.ink else { break };
            let Some(below) = self.names.get(name) else { break };
            (origin.name, origin.line, next) = (name.to_owned(), below.line, below);
        }
        origin
    }
}

// `box` belongs to the language, so it has one more `_` in the code.
pub(crate) fn is_called(in_file: &str, in_code: &str) -> bool {
    // Most names already differ here, and each colour is looked for among all of them.
    if in_file.as_bytes().first() != in_code.as_bytes().first() {
        return false;
    }
    let in_code = in_code.trim_end_matches('_');
    in_file.len() == in_code.len()
        && in_file.bytes().zip(in_code.bytes()).all(|(file, code)| file == code || (file == b'-' && code == b'_'))
}

// Only if it's likely to be meant.
fn nearest(name: &str, names: &[&'static str]) -> Option<String> {
    if name.len() > LONGEST_NAME {
        return None;
    }
    let most = (name.chars().count() / 3).max(1);
    let near = names.iter().map(|known| (distance(name, known), *known)).min_by_key(|(distance, _)| *distance);
    near.filter(|(distance, _)| *distance <= most).map(|(_, known)| known.trim_end_matches('_').replace('_', "-"))
}

// How many letters have to change, come or go.
fn distance(one: &str, other: &str) -> usize {
    let other: Vec<char> =
        other.trim_end_matches('_').chars().map(|sign| if sign == '_' { '-' } else { sign }).collect();
    let mut row: Vec<usize> = (0..=other.len()).collect();
    for (index, sign) in one.chars().enumerate() {
        let mut before = index;
        let mut last = index + 1;
        for (place, known) in other.iter().enumerate() {
            let Some(above) = row.get(place + 1).copied() else { break };
            let next = (before + usize::from(sign != *known)).min(above + 1).min(last + 1);
            if let Some(cell) = row.get_mut(place) {
                *cell = last;
            }
            (before, last) = (above, next);
        }
        if let Some(cell) = row.last_mut() {
            *cell = last;
        }
    }
    row.last().copied().unwrap_or(usize::MAX)
}

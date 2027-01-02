use std::borrow::Cow;
use std::fmt::{Formatter, Result as FmtResult};

use serde::de::{MapAccess, Visitor};
use serde::{Deserialize, Deserializer};
use serde_json::from_str;
use serde_json::value::RawValue;

use crate::fault::{Faults, Problem, quoted};
use crate::limits::{DEPTH, FILE, LIST, NAMES};

// A file with the lines of its values, which `serde_json::Value` doesn't keep.
#[derive(Clone, Debug)]
pub struct Node {
    // From 1. It's 0 in a theme of ours. Where groups have melted together, it's the one of the theme on top.
    pub line: u32,
    pub value: Value,
}

#[derive(Clone, Debug)]
pub enum Value {
    Null,
    // Something is wrong with it, which has been said already.
    Broken,
    Flag(bool),
    Number(f64),
    Text(Box<str>),
    List(Vec<Node>),
    Group(Vec<(Box<str>, Node)>),
}

impl Node {
    // None if not even the brackets can be followed.
    pub fn parse(data: &[u8], faults: &mut Faults) -> Option<Self> {
        if data.len() > FILE {
            faults.add_whole(Problem::TooLarge);
            return None;
        }
        // Every second byte of UTF-16 is zero.
        let text = str::from_utf8(data).ok().filter(|text| !text.contains('\0'));
        let Some(text) = text else {
            faults.add_whole(Problem::Encoding);
            return None;
        };
        // Some editors on Windows put it there.
        let text = text.strip_prefix('\u{feff}').unwrap_or(text);
        match from_str::<&RawValue>(text) {
            Ok(whole) => {
                let breaks = text.bytes().enumerate().filter(|(_, byte)| *byte == b'\n').map(|(place, _)| place);
                Some(Reading { text, breaks: breaks.collect(), faults }.node(whole, 1, 0))
            }
            Err(error) => {
                faults.add(error.line().max(1).try_into().unwrap_or(u32::MAX), Problem::Syntax);
                None
            }
        }
    }

    // For a theme of ours, in which nobody has to look for a line.
    pub fn own(mut self) -> Self {
        self.line = 0;
        self.value = match self.value {
            Value::List(list) => Value::List(list.into_iter().map(Self::own).collect()),
            Value::Group(group) => Value::Group(group.into_iter().map(|(name, node)| (name, node.own())).collect()),
            value => value,
        };
        self
    }

    pub fn get(&self, name: &str) -> Option<&Self> {
        self.group().iter().find(|(known, _)| **known == *name).map(|(_, node)| node)
    }

    // Steps with dots between them.
    pub fn at(&self, path: &str) -> Option<&Self> {
        path.split('.').try_fold(self, |node, name| node.get(name))
    }

    pub fn group(&self) -> &[(Box<str>, Self)] {
        match &self.value {
            Value::Group(group) => group,
            _ => &[],
        }
    }

    pub fn text(&self) -> Option<&str> {
        match &self.value {
            Value::Text(text) => Some(text),
            _ => None,
        }
    }

    pub fn number(&self) -> Option<f64> {
        match self.value {
            Value::Number(number) => Some(number),
            _ => None,
        }
    }

    // Groups melt together name by name. Anything else of `other` takes the place of what is here.
    pub fn cover(&mut self, other: &Self) {
        match (&mut self.value, &other.value) {
            (Value::Group(own), Value::Group(others)) => {
                self.line = other.line;
                for (name, node) in others {
                    match own.iter_mut().find(|(known, _)| known == name) {
                        Some((_, known)) => known.cover(node),
                        None => own.push((name.clone(), node.clone())),
                    }
                }
            }
            _ => *self = other.clone(),
        }
    }
}

struct Reading<'a> {
    text: &'a str,
    // Where lines end.
    breaks: Vec<usize>,
    faults: &'a mut Faults,
}

impl Reading<'_> {
    fn node(&mut self, raw: &RawValue, line: u32, depth: usize) -> Node {
        let value = self.value(raw, depth).unwrap_or_else(|problem| {
            self.faults.add(line, problem);
            Value::Broken
        });
        Node { line, value }
    }

    fn value(&mut self, raw: &RawValue, depth: usize) -> Result<Value, Problem> {
        let here = raw.get();
        Ok(match here.as_bytes().first() {
            Some(b'{' | b'[') if depth == DEPTH => return Err(Problem::TooDeep),
            Some(b'{') => {
                let Pairs(pairs) = from_str(here).map_err(|_| Problem::Syntax)?;
                if pairs.len() > NAMES {
                    return Err(Problem::TooManyNames);
                }
                let mut group: Vec<(Box<str>, Node)> = Vec::with_capacity(pairs.len());
                for (name, raw) in pairs {
                    let line = self.line_of_name(raw);
                    if group.iter().any(|(known, _)| **known == *name) {
                        self.faults.add(line, Problem::Twice { name: quoted(&name) });
                    } else {
                        group.push((name.into(), self.node(raw, line, depth + 1)));
                    }
                }
                Value::Group(group)
            }
            Some(b'[') => {
                let list: Vec<&RawValue> = from_str(here).map_err(|_| Problem::Syntax)?;
                if list.len() > LIST {
                    return Err(Problem::LongList);
                }
                let list = list.into_iter().map(|raw| {
                    let line = self.line_at(self.place(raw));
                    self.node(raw, line, depth + 1)
                });
                Value::List(list.collect())
            }
            Some(b'"') => Value::Text(from_str(here).map_err(|_| Problem::Syntax)?),
            Some(b't') => Value::Flag(true),
            Some(b'f') => Value::Flag(false),
            Some(b'n') => Value::Null,
            _ => Value::Number(from_str(here).map_err(|_| Problem::Number)?),
        })
    }

    // Each part of the file is a piece of `text`, so its address tells where it is.
    fn place(&self, raw: &RawValue) -> usize {
        raw.get().as_ptr().addr().saturating_sub(self.text.as_ptr().addr())
    }

    fn line_at(&self, place: usize) -> u32 {
        u32::try_from(self.breaks.partition_point(|end| *end < place)).unwrap_or(u32::MAX - 1) + 1
    }

    // The value can begin further down.
    fn line_of_name(&self, raw: &RawValue) -> u32 {
        let before = self.text.get(..self.place(raw)).unwrap_or_default();
        self.line_at(before.trim_end().trim_end_matches(':').trim_end().len())
    }
}

// Keeps every name, also one that comes twice.
struct Pairs<'a>(Vec<(Cow<'a, str>, &'a RawValue)>);

impl<'de> Deserialize<'de> for Pairs<'de> {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserializer.deserialize_map(PairsVisitor)
    }
}

struct PairsVisitor;

impl<'de> Visitor<'de> for PairsVisitor {
    type Value = Pairs<'de>;

    fn expecting(&self, formatter: &mut Formatter<'_>) -> FmtResult {
        formatter.write_str("a group")
    }

    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Pairs<'de>, A::Error> {
        let mut pairs = Vec::new();
        while let Some(pair) = map.next_entry()? {
            pairs.push(pair);
        }
        Ok(Pairs(pairs))
    }
}

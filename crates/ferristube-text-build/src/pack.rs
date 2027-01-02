use std::collections::HashMap;

use anyhow::{Context, Result};
use miniz_oxide::deflate::compress_to_vec;

use crate::catalog::Entry;
use crate::template::{Part, Template};

const LEVEL: u8 = 10;
// Where the packed text says that a language has nothing.
const NOTHING: u16 = u16::MAX;

// Places and links become single signs that no text can have, so that the app never has to look for a name. Places are
// 1 to 8, links begin with 0x10 to 0x17 and end with 0x18 to 0x1f.
pub fn encode(entry: &Entry, text: &str) -> Result<String, String> {
    let at = |names: &[String], name: &String, first: u8| {
        let place = names.iter().position(|known| known == name).and_then(|at| u8::try_from(at).ok());
        place.map(|place| char::from(first + place)).ok_or_else(|| format!("`{name}` isn't known"))
    };
    let mut packed = String::with_capacity(text.len());
    for part in Template::read(text)?.0 {
        match part {
            Part::Words(words) => packed.push_str(&words),
            Part::Place(name) => packed.push(at(&entry.places, &name, 1)?),
            Part::Open(name) => packed.push(at(&entry.links, &name, 0x10)?),
            Part::Close(name) => packed.push(at(&entry.links, &name, 0x18)?),
        }
    }
    Ok(packed)
}

// How many versions and how many different texts there are, which text each version has, how long each one is, and
// then all of them in a row. Numbers have two bytes, the lower one first.
pub fn pack(slots: &[Option<String>]) -> Result<Vec<u8>> {
    let mut numbers: HashMap<&str, u16> = HashMap::new();
    let (mut lengths, mut texts, mut places) = (Vec::new(), Vec::new(), Vec::new());
    let too_many = "a language has too many texts, or one is too long";
    for slot in slots {
        let number = match slot {
            None => NOTHING,
            Some(text) => match numbers.get(text.as_str()) {
                Some(number) => *number,
                None => {
                    let number = u16::try_from(numbers.len()).ok().filter(|number| *number < NOTHING);
                    let number = number.context(too_many)?;
                    numbers.insert(text, number);
                    lengths.extend(u16::try_from(text.len()).context(too_many)?.to_le_bytes());
                    texts.extend(text.bytes());
                    number
                }
            },
        };
        places.extend(number.to_le_bytes());
    }
    let mut block = Vec::with_capacity(4 + places.len() + lengths.len() + texts.len());
    block.extend(u16::try_from(slots.len()).context(too_many)?.to_le_bytes());
    block.extend(u16::try_from(numbers.len()).context(too_many)?.to_le_bytes());
    for part in [places, lengths, texts] {
        block.extend(part);
    }
    Ok(compress_to_vec(&block, LEVEL))
}

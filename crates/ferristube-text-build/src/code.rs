use std::fmt::{Result as FmtResult, Write};

use crate::catalog::{COUNT, Catalog, Entry};
use crate::codes::PARENTS;
use crate::made_up::english;
use crate::pack::encode;

pub struct Packed {
    pub code: String,
    pub standard: String,
    pub is_right_to_left: bool,
    pub checked: u8,
    // The name of its file, beside the generated code.
    pub file: String,
}

pub fn write(catalog: &Catalog, languages: &[Packed]) -> anyhow::Result<String> {
    let mut code = String::new();
    write_lists(&mut code, catalog, languages)?;
    let mut area = "";
    for entry in &catalog.entries {
        let (of, _) = entry.name.split_once('.').unwrap_or_default();
        if of != area {
            if !area.is_empty() {
                code.push_str("}\n");
            }
            area = of;
            writeln!(code, "pub mod {area} {{")?;
        }
        write_entry(&mut code, entry)?;
    }
    if !area.is_empty() {
        code.push_str("}\n");
    }
    Ok(code)
}

fn write_lists(code: &mut String, catalog: &Catalog, languages: &[Packed]) -> anyhow::Result<()> {
    writeln!(code, "pub(crate) static ENGLISH: [&str; {}] = [", catalog.size)?;
    for entry in &catalog.entries {
        for text in english(entry) {
            let text = encode(entry, &text).map_err(anyhow::Error::msg)?;
            writeln!(code, "    {text:?},")?;
        }
    }
    writeln!(code, "];\npub(crate) static PARENTS: [(&str, &str); {}] = {PARENTS:?};", PARENTS.len())?;
    writeln!(code, "pub(crate) const LANGUAGES: usize = {};", languages.len())?;
    writeln!(code, "pub(crate) static BLOCKS: [crate::language::Block; LANGUAGES] = [")?;
    for Packed { code: name, standard, is_right_to_left, checked, file } in languages {
        writeln!(
            code,
            "    crate::language::Block {{ code: {name:?}, standard: {standard:?}, \
             is_right_to_left: {is_right_to_left}, checked: {checked}, \
             packed: include_bytes!(concat!(env!(\"OUT_DIR\"), \"/{file}\")) }},"
        )?;
    }
    code.push_str("];\n");
    Ok(())
}

fn type_name(name: &str) -> String {
    let parts = name.split('_').map(|part| {
        let mut letters = part.chars();
        letters.next().map(|first| first.to_ascii_uppercase()).into_iter().chain(letters).collect::<String>()
    });
    parts.collect()
}

fn write_entry(code: &mut String, entry: &Entry) -> FmtResult {
    let (_, name) = entry.name.split_once('.').unwrap_or_default();
    let (first, english) = (entry.first, &entry.english);
    let named: Vec<_> = entry.places.iter().filter(|place| *place != COUNT).collect();
    let shown = english.get("other").or_else(|| english.values().next_back()).map_or("", String::as_str);
    let about = format!("    /// `{}`\n", shown.replace('\n', " ").replace('`', "'"));
    if entry.size() == 1 && entry.places.is_empty() && entry.links.is_empty() {
        return writeln!(code, "{about}    pub const {}: crate::Text = crate::Text({first});", name.to_uppercase());
    }
    let (mut wants, mut version) = (Vec::new(), "0".to_owned());
    let of = type_name(name);
    if !entry.variants.is_empty() {
        writeln!(code, "    #[derive(Clone, Copy, Debug, PartialEq, Eq)]\n    pub enum {of}Variant {{")?;
        for variant in &entry.variants {
            writeln!(code, "        {},", type_name(variant))?;
        }
        code.push_str("    }\n");
        wants.push(format!("variant: {of}Variant"));
        "variant as usize".clone_into(&mut version);
    }
    if entry.has_count {
        wants.push("count: impl Into<crate::Count>".to_owned());
    }
    // Two names beside each other could change places without anybody noticing.
    let values = if let [one] = &*named {
        wants.push(format!("{one}: &str"));
        format!("&[{one}]")
    } else if named.is_empty() {
        "&[]".to_owned()
    } else {
        writeln!(code, "    #[derive(Clone, Copy, Debug)]\n    pub struct {of}Values<'a> {{")?;
        for place in &named {
            writeln!(code, "        pub {place}: &'a str,")?;
        }
        code.push_str("    }\n");
        wants.push(format!("values: {of}Values<'_>"));
        let values: Vec<_> = named.iter().map(|place| format!("values.{place}")).collect();
        format!("&[{}]", values.join(", "))
    };
    let made = if entry.has_count {
        format!("crate::fill::counted({first}, {version}, &count.into(), {values}, &mut links)")
    } else {
        format!("crate::fill::filled({first}, {version}, {values}, &mut links)")
    };
    let wants = wants.join(", ");
    if entry.links.is_empty() {
        let made = made.replace("&mut links", "&mut []");
        return writeln!(code, "{about}    pub fn {name}({wants}) -> String {{\n        {made}\n    }}");
    }
    writeln!(code, "    #[derive(Clone, Debug)]\n    pub struct {of}Parts {{\n        pub text: String,")?;
    for link in &entry.links {
        writeln!(code, "        pub {link}: std::ops::Range<usize>,")?;
    }
    code.push_str("    }\n");
    let links = entry.links.join(", ");
    writeln!(
        code,
        "{about}    pub fn {name}({wants}) -> {of}Parts {{\n        let mut links = [const {{ 0..0 }}; {}];\n        \
         let text = {made};\n        let [{links}] = links;\n        {of}Parts {{ text, {links} }}\n    }}",
        entry.links.len()
    )
}

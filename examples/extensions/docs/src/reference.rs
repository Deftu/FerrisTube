use std::fmt::Write;
use std::path::Path;

use anyhow::{Context, Result, bail};
use wit_parser::{
    Docs, Function, Handle, Interface, InterfaceId, Resolve, Type, TypeDef, TypeDefKind, TypeOwner, World, WorldItem,
    WorldKey,
};

const INTRO: &str = "\
# Reference

<!-- Written by examples/extensions/docs from crates/ferristube-wasm/wit/extension.wit. Change it there. -->

This page is generated from [`extension.wit`](https://github.com/Deftu/FerrisTube/blob/main/crates/ferristube-wasm/wit/extension.wit), the file that defines the \
interface, and uses its names. Rust writes them differently: `playing-changed` is `Event::PlayingChanged`, and \
`is-live` is `is_live`.
";

pub fn page(wit: &Path) -> Result<String> {
    let mut resolve = Resolve::default();
    let id = resolve.push_file(wit)?;
    let package = &resolve.packages[id];
    let mut page = String::from(INTRO);
    writeln!(page, "\nPackage `{}`.\n", package.name)?;
    write_docs(&mut page, &without_licence(&package.docs), "")?;

    let types = *package.interfaces.get("types").context("the interface has no types")?;
    let (exported, imported): (Vec<_>, Vec<_>) =
        package.interfaces.iter().filter(|(_, id)| **id != types).partition(|(_, id)| is_exported(&resolve, **id));
    writeln!(page, "## What you can call\n")?;
    for (name, id) in imported {
        write_interface(&mut page, &resolve, name, &resolve.interfaces[*id])?;
    }
    writeln!(page, "## What FerrisTube calls\n")?;
    for (name, id) in exported {
        write_interface(&mut page, &resolve, name, &resolve.interfaces[*id])?;
    }
    writeln!(page, "## Types\n")?;
    for (name, id) in &resolve.interfaces[types].types {
        write_type(&mut page, &resolve, name, &resolve.types[*id], "###")?;
    }
    writeln!(page, "## Worlds\n")?;
    for (name, id) in &package.worlds {
        write_world(&mut page, &resolve, name, &resolve.worlds[*id])?;
    }
    Ok(tidy(&page))
}

// The parser takes the licence at the top of the file for a part of the package's description.
fn without_licence(docs: &Docs) -> Docs {
    let is_licence = |line: &&str| line.starts_with("SPDX-") || line.starts_with("Copyright");
    let lines = docs.contents.iter().flat_map(|text| text.lines());
    let text: Vec<_> = lines.skip_while(|line| is_licence(&line.trim_start()) || line.is_empty()).collect();
    Docs { contents: Some(text.join("\n")) }
}

// At most one empty line, and no spaces at the end of any.
fn tidy(page: &str) -> String {
    let mut tidied = String::with_capacity(page.len());
    for line in page.trim_end().lines().map(str::trim_end) {
        if !line.is_empty() || !tidied.ends_with("\n\n") {
            tidied.push_str(line);
            tidied.push('\n');
        }
    }
    tidied
}

fn is_exported(resolve: &Resolve, id: InterfaceId) -> bool {
    let is_it = |item: &WorldItem| matches!(item, WorldItem::Interface { id: exported, .. } if *exported == id);
    resolve.worlds.iter().any(|(_, world)| world.exports.values().any(is_it))
}

fn write_interface(page: &mut String, resolve: &Resolve, name: &str, interface: &Interface) -> Result<()> {
    writeln!(page, "### `{name}`\n")?;
    write_docs(page, &interface.docs, "")?;
    for function in interface.functions.values() {
        writeln!(page, "- `{}`", signature(resolve, function))?;
        write_item_docs(page, &function.docs)?;
    }
    page.push('\n');
    for (name, id) in &interface.types {
        // The others only stand for one of "Types", which are listed there.
        if !matches!(resolve.types[*id].kind, TypeDefKind::Type(_)) {
            write_type(page, resolve, name, &resolve.types[*id], "####")?;
        }
    }
    Ok(())
}

fn signature(resolve: &Resolve, function: &Function) -> String {
    let parameters = function.params.iter().map(|it| format!("{}: {}", it.name, type_name(resolve, &it.ty)));
    let result = function.result.map(|it| format!(" -> {}", type_name(resolve, &it))).unwrap_or_default();
    format!("{}({}){result}", function.name, parameters.collect::<Vec<_>>().join(", "))
}

fn write_type(page: &mut String, resolve: &Resolve, name: &str, definition: &TypeDef, heading: &str) -> Result<()> {
    let kind = definition.kind.as_str();
    writeln!(page, "{heading} {kind} `{name}`\n")?;
    write_docs(page, &definition.docs, "")?;
    let typed = |name: &str, ty: Option<&Type>| match ty {
        Some(ty) => format!("- `{name}`: `{}`", type_name(resolve, ty)),
        None => format!("- `{name}`"),
    };
    let mut item = |line: String, docs: &Docs| -> Result<()> {
        writeln!(page, "{line}")?;
        write_item_docs(page, docs)
    };
    match &definition.kind {
        TypeDefKind::Record(record) => {
            for field in &record.fields {
                item(typed(&field.name, Some(&field.ty)), &field.docs)?;
            }
        }
        TypeDefKind::Variant(variant) => {
            for case in &variant.cases {
                item(typed(&case.name, case.ty.as_ref()), &case.docs)?;
            }
        }
        TypeDefKind::Enum(cases) => {
            for case in &cases.cases {
                item(typed(&case.name, None), &case.docs)?;
            }
        }
        other => bail!("the reference can't show a {} yet", other.as_str()),
    }
    page.push('\n');
    Ok(())
}

fn write_world(page: &mut String, resolve: &Resolve, name: &str, world: &World) -> Result<()> {
    writeln!(page, "### `{name}`\n")?;
    write_docs(page, &world.docs, "")?;
    for (what, items) in [("Imports", &world.imports), ("Exports", &world.exports)] {
        let names: Vec<_> = items
            .iter()
            .map(|(key, _)| match key {
                WorldKey::Name(name) => format!("`{name}`"),
                WorldKey::Interface(id) => {
                    format!("`{}`", resolve.interfaces[*id].name.as_deref().unwrap_or_default())
                }
            })
            .collect();
        if !names.is_empty() {
            writeln!(page, "- {what}: {}", names.join(", "))?;
        }
    }
    page.push('\n');
    Ok(())
}

fn type_name(resolve: &Resolve, ty: &Type) -> String {
    let Type::Id(id) = ty else { return simple(ty).to_owned() };
    let definition = &resolve.types[*id];
    if let (Some(name), TypeOwner::Interface(_)) = (&definition.name, definition.owner) {
        return name.clone();
    }
    let of = |ty: &Type| type_name(resolve, ty);
    let or_nothing = |ty: &Option<Type>| ty.as_ref().map_or("_".to_owned(), of);
    match &definition.kind {
        TypeDefKind::Option(inner) => format!("option<{}>", of(inner)),
        TypeDefKind::List(inner) => format!("list<{}>", of(inner)),
        TypeDefKind::Tuple(tuple) => format!("tuple<{}>", tuple.types.iter().map(of).collect::<Vec<_>>().join(", ")),
        TypeDefKind::Result(result) => match (&result.ok, &result.err) {
            (None, None) => "result".to_owned(),
            (ok, None) => format!("result<{}>", or_nothing(ok)),
            (ok, err) => format!("result<{}, {}>", or_nothing(ok), or_nothing(err)),
        },
        TypeDefKind::Handle(Handle::Own(id) | Handle::Borrow(id)) => of(&Type::Id(*id)),
        other => other.as_str().to_owned(),
    }
}

fn simple(ty: &Type) -> &'static str {
    match ty {
        Type::Bool => "bool",
        Type::U8 => "u8",
        Type::S8 => "s8",
        Type::U16 => "u16",
        Type::S16 => "s16",
        Type::U32 => "u32",
        Type::S32 => "s32",
        Type::U64 => "u64",
        Type::S64 => "s64",
        Type::F32 => "f32",
        Type::F64 => "f64",
        Type::Char => "char",
        Type::String => "string",
        Type::ErrorContext => "error-context",
        Type::Id(_) => "",
    }
}

fn write_docs(page: &mut String, docs: &Docs, indent: &str) -> Result<()> {
    if let Some(text) = &docs.contents {
        text.trim().lines().try_for_each(|line| writeln!(page, "{indent}{}", line.trim()))?;
        page.push('\n');
    }
    Ok(())
}

// Under a point of a list.
fn write_item_docs(page: &mut String, docs: &Docs) -> Result<()> {
    if docs.contents.is_some() {
        page.push('\n');
    }
    write_docs(page, docs, "  ")
}

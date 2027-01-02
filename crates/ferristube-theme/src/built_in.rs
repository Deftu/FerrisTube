use std::sync::LazyLock;

use crate::fault::Faults;
use crate::theme::{Device, SECTIONS, Theme, Variant};
use crate::tree::{Node, Value};

pub(crate) const IDS: [&str; 2] = ["youtube", "material"];

const YOUTUBE: &str = include_str!("../themes/youtube.json");
const MATERIAL: &str = include_str!("../themes/material.json");

// What every other theme starts from.
pub(crate) struct Base {
    computer: Node,
    phone: Node,
    light: Node,
    dark: Node,
    black: Node,
}

static BASE: LazyLock<Base> = LazyLock::new(|| {
    let own = own_file(YOUTUBE);
    let colors = |name: &str| own.at("colors").and_then(|colors| colors.get(name)).cloned().unwrap_or_else(empty);
    let mut computer = empty();
    computer.cover_sections(&own);
    let mut phone = computer.clone();
    own.get("phone").inspect(|own| phone.cover_sections(own));
    let (light, dark) = (colors("light"), colors("dark"));
    let mut black = dark.clone();
    black.cover(&colors("black"));
    Base { computer, phone, light, dark, black }
});

impl Base {
    pub fn get() -> &'static Self {
        &BASE
    }

    pub fn of(&self, device: Device) -> &Node {
        match device {
            Device::Computer => &self.computer,
            Device::Phone => &self.phone,
        }
    }

    pub fn colors(&self, variant: Variant) -> &Node {
        match variant {
            Variant::Light => &self.light,
            Variant::Dark => &self.dark,
            Variant::Black => &self.black,
        }
    }
}

pub(crate) fn empty() -> Node {
    Node { line: 0, value: Value::Group(Vec::new()) }
}

fn own_file(text: &str) -> Node {
    let node = Node::parse(text.as_bytes(), &mut Faults::default());
    node.expect("the themes that come with the app are valid JSON").own()
}

impl Node {
    pub(crate) fn cover_sections(&mut self, other: &Self) {
        let sections = other.group().iter().filter(|(name, _)| SECTIONS.contains(&&**name));
        self.cover(&Self { line: other.line, value: Value::Group(sections.cloned().collect()) });
    }
}

impl Theme {
    // YouTube's colours, and a black of our own.
    pub fn youtube() -> Self {
        Self::own(&own_file(YOUTUBE))
    }

    pub fn material() -> Self {
        Self::own(&own_file(MATERIAL))
    }
}

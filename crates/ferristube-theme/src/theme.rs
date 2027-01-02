use std::sync::Arc;

use ferristube_package::is_website;
use ferristube_package::text::{is_longer, is_plain};
use semver::Version;

use crate::built_in::{Base, IDS, empty};
use crate::color::Color;
use crate::contrast::{Cases, check_full};
use crate::fault::{Faults, Problem, Wanted, quoted};
use crate::font::{Credit, Font};
use crate::limits::{ID, LABEL, TEXT};
use crate::look::{Colors, Letters, Look, Motion, OwnFamily, Parts, Shadow, Space, States};
use crate::package::{Files, Fonts, read_fonts};
use crate::palette::Palette;
use crate::reader::Reader;
use crate::tree::Node;

// Of a theme's file name, for a single text and for a package.
pub const ENDING: &str = "ferristube-theme";

const FORMAT: f64 = 1.0;
const APP: &str = env!("CARGO_PKG_VERSION");

const NAMES: &[&str] = &[
    "theme",
    "app",
    "id",
    "name",
    "author",
    "version",
    "description",
    "license",
    "website",
    "palette",
    "fonts",
    "colors",
    "states",
    "type",
    "space",
    "shadows",
    "motion",
    "parts",
    "phone",
];
pub(crate) const SECTIONS: &[&str] = &["states", "type", "space", "shadows", "motion", "parts"];

// Whoever sets the first one of these also has to set what lies on it.
const PAIRS: [(&str, &str); 7] = [
    ("main", "on-main"),
    ("soft", "on-soft"),
    ("chosen", "on-chosen"),
    ("control", "on-control"),
    ("mark", "on-mark"),
    ("error", "on-error"),
    ("notice", "on-notice"),
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Variant {
    Light,
    Dark,
    // For a screen that turns black pixels off.
    Black,
}

impl Variant {
    pub const ALL: [Self; 3] = [Self::Light, Self::Dark, Self::Black];

    // As it's called in a theme.
    pub fn name(self) -> &'static str {
        match self {
            Self::Light => "light",
            Self::Dark => "dark",
            Self::Black => "black",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Device {
    Computer,
    Phone,
}

// What a look depends on beside its theme.
#[derive(Clone, Copy, Debug)]
pub struct Wish {
    pub variant: Variant,
    pub device: Device,
    // Instead of the theme's own, if `Theme::has_choice`.
    pub palette: Option<Palette>,
    // How much of what is behind the window shows on its pages, from 0 to 1. Quiet text comes closer to the usual one
    // then, because nobody knows what is behind it.
    pub see_through: f32,
}

impl Wish {
    pub fn new(variant: Variant, device: Device) -> Self {
        Self { variant, device, palette: None, see_through: 0.0 }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Info {
    // Never changes, so that an update finds what it replaces.
    pub id: String,
    pub name: String,
    pub author: String,
    pub version: Version,
    pub description: String,
    // By its SPDX name.
    pub license: String,
    pub website: Option<String>,
}

// Has passed every check.
#[derive(Clone, Debug)]
pub struct Theme {
    pub info: Info,
    fonts: Vec<Font>,
    credits: Vec<Credit>,
    variants: Vec<Variant>,
    palette: Option<Palette>,
    has_choice: bool,
    families: Vec<OwnFamily>,
    computer: Arc<Node>,
    phone: Arc<Node>,
    // In the order of `Variant::ALL`.
    colors: [Arc<Node>; 3],
}

impl Theme {
    // A single text or a package. Everything that's wrong with it comes at once.
    pub fn read(data: &[u8]) -> Result<Self, Faults> {
        let mut faults = Faults::default();
        let theme = Self::read_with(data, &mut faults);
        theme.filter(|_| faults.is_empty()).ok_or_else(|| faults.sorted())
    }

    fn read_with(data: &[u8], faults: &mut Faults) -> Option<Self> {
        let files = match data.starts_with(b"PK") {
            true => Some(Files::read(data).map_err(|problem| faults.add_whole(problem)).ok()?),
            false => None,
        };
        let file = Node::parse(files.as_ref().map_or(data, |files| &files.text), faults)?;
        // Before everything else, because a newer theme can have names that this version doesn't know.
        if let Err(problem) = check_age(&file) {
            faults.add_whole(problem);
            return None;
        }
        check_top(&file, faults);
        let info = read_info(&file, faults);
        let Fonts { fonts, credits, families } = read_fonts(file.get("fonts"), files, faults);
        let theme = Self { fonts, credits, ..Self::assemble(&file, info, families, faults) };
        theme.check(faults);
        Some(theme)
    }

    pub(crate) fn own(file: &Node) -> Self {
        let info = read_info(file, &mut Faults::default());
        Self::assemble(file, info, Vec::new(), &mut Faults::default())
    }

    fn assemble(file: &Node, info: Info, families: Vec<OwnFamily>, faults: &mut Faults) -> Self {
        let base = Base::get();
        let layered = |device| {
            let mut tree = base.of(device).clone();
            tree.cover_sections(file);
            tree
        };
        let (computer, mut phone) = (layered(Device::Computer), layered(Device::Phone));
        file.get("phone").inspect(|file| phone.cover_sections(file));
        let own = |variant: Variant| file.get("colors").and_then(|colors| colors.get(variant.name()));
        let colors = Variant::ALL.map(|variant| {
            let mut colors = base.colors(variant).clone();
            if variant == Variant::Black {
                own(Variant::Dark).inspect(|dark| colors.cover(dark));
            }
            own(variant).inspect(|own| colors.cover(own));
            Arc::new(colors)
        });
        let has_colors = file.get("colors").is_some_and(|colors| !colors.group().is_empty());
        let variants = Variant::ALL.into_iter().filter(|variant| !has_colors || own(*variant).is_some()).collect();
        let (palette, has_choice) = file.get("palette").map_or((None, false), |palette| read_palette(palette, faults));
        Self {
            info,
            fonts: Vec::new(),
            credits: Vec::new(),
            variants,
            palette,
            has_choice,
            families,
            computer: Arc::new(computer),
            phone: Arc::new(phone),
            colors,
        }
    }

    // Which ones there are colours for.
    pub fn variants(&self) -> &[Variant] {
        &self.variants
    }

    // Whether the theme lets people pick another colour.
    pub fn has_choice(&self) -> bool {
        self.has_choice
    }

    // For the text system, before the first `Look` of this theme is drawn. Written by us from what was in the package.
    pub fn fonts(&self) -> &[Font] {
        &self.fonts
    }

    // Who made the fonts, and their licences.
    pub fn credits(&self) -> &[Credit] {
        &self.credits
    }

    pub fn look(&self, wish: &Wish) -> Look {
        let (faults, palette) = (&mut Faults::default(), wish.palette.as_ref().filter(|_| self.has_choice));
        let palette = palette.or(self.palette.as_ref());
        let mut colors = self.read_colors(wish.variant, palette, faults);
        if wish.see_through > 0.0 {
            let louder = |color: Color, by: f32| color.mixed(colors.text, by * wish.see_through);
            let (quiet, link, control) =
                (louder(colors.quiet, 1.5), louder(colors.link, 1.0), louder(colors.control, 1.0));
            colors = Colors { quiet, link, control, ..colors };
        }
        self.work_out(wish.device, colors, &mut Reader::new(self.colors_of(wish.variant), palette, faults))
    }

    fn parts_of(&self, device: Device) -> &Node {
        match device {
            Device::Computer => &self.computer,
            Device::Phone => &self.phone,
        }
    }

    fn colors_of(&self, variant: Variant) -> &Node {
        let [light, dark, black] = &self.colors;
        match variant {
            Variant::Light => light,
            Variant::Dark => dark,
            Variant::Black => black,
        }
    }

    fn read_colors(&self, variant: Variant, palette: Option<&Palette>, faults: &mut Faults) -> Colors {
        let names = self.colors_of(variant);
        Reader::new(names, palette, faults)
            .enter("colors", names, |reader| reader.enter(variant.name(), names, |reader| Colors::read(reader, names)))
    }

    fn work_out<'a>(&'a self, device: Device, colors: Colors, reader: &mut Reader<'_, 'a>) -> Look {
        let tree = self.parts_of(device);
        reader.learn_colors(colors.named());
        let states = reader.field(tree, "states", States::read);
        reader.learn_states(states.hover, states.press);
        let empty = empty();
        let usual =
            [Device::Computer, Device::Phone].map(|device| Base::get().of(device).get("type").unwrap_or(&empty));
        Look {
            colors,
            states,
            letters: reader.field(tree, "type", |reader, node| Letters::read(reader, node, usual, &self.families)),
            space: reader.field(tree, "space", Space::read),
            motion: reader.field(tree, "motion", Motion::read),
            parts: reader.field(tree, "parts", Parts::read),
            shadows: reader.field(tree, "shadows", Shadow::read_levels),
        }
    }

    fn check(&self, faults: &mut Faults) {
        const DEVICES: [Device; 2] = [Device::Computer, Device::Phone];
        let palette = self.palette.as_ref();
        let all: Vec<(Variant, Colors)> =
            self.variants.iter().map(|variant| (*variant, self.read_colors(*variant, palette, faults))).collect();
        for (variant, colors) in &all {
            let names = self.colors_of(*variant);
            let mut reader = Reader::new(names, palette, faults);
            for device in DEVICES {
                self.work_out(device, colors.clone(), &mut reader);
                if let Some(parts) = self.parts_of(device).get("parts") {
                    check_full(&mut reader, names, parts);
                }
            }
        }
        // A colour that can't be read is clear here, and would only look too faint as well.
        if !faults.is_empty() {
            return;
        }
        for (variant, colors) in &all {
            let mut cases = Cases::default();
            let names = self.colors_of(*variant);
            let mut reader = Reader::new(names, palette, faults);
            reader.learn_colors(colors.named());
            for device in DEVICES {
                if let Some(parts) = self.parts_of(device).get("parts") {
                    cases.collect(&mut reader, names, parts);
                }
            }
            cases.check(variant.name(), palette, |line, problem| faults.add(line, problem));
        }
    }
}

fn check_age(file: &Node) -> Result<(), Problem> {
    match file.get("theme").and_then(Node::number) {
        Some(FORMAT) => {}
        Some(format) if format > FORMAT => return Err(Problem::NewerFormat),
        _ => return Err(Problem::NoFormat),
    }
    let needs = file.get("app").and_then(Node::text).and_then(|app| Version::parse(app).ok()).ok_or(Problem::NoApp)?;
    let own = Version::parse(APP).expect("Cargo only takes valid versions");
    if needs > own { Err(Problem::OlderApp { needs, own }) } else { Ok(()) }
}

fn check_top(file: &Node, faults: &mut Faults) {
    let empty = empty();
    let mut reader = Reader::new(&empty, None, faults);
    reader.check_names(file, NAMES);
    if let Some(phone) = file.get("phone") {
        reader.enter("phone", phone, |reader| reader.check_names(phone, SECTIONS));
    }
    let Some(colors) = file.get("colors") else { return };
    reader.enter("colors", colors, |reader| {
        reader.check_names(colors, &["light", "dark", "black"]);
        for (name, variant) in colors.group() {
            reader.enter(name, variant, |reader| {
                reader.check_names(variant, Colors::NAMES);
                let pairs = PAIRS.iter().filter(|_| **name != *"black");
                for (name, partner) in pairs {
                    if let (Some(node), None) = (variant.get(name), variant.get(partner)) {
                        reader.fault(node, Problem::Pair { name, partner });
                    }
                }
            });
        }
        if let (Some(black), None) = (colors.get("black"), colors.get("dark")) {
            reader.fault(black, Problem::BlackAlone);
        }
    });
}

fn read_info(file: &Node, faults: &mut Faults) -> Info {
    let mut needed = |name: &str| match file.get(name) {
        Some(node) => (node.line, node.text().unwrap_or_default().to_owned()),
        None => {
            faults.add_whole(Problem::Missing { name: name.to_owned() });
            // Nothing else has to be said about it.
            (0, String::new())
        }
    };
    let id = needed("id");
    let labels = ["name", "author", "license"].map(|name| (name, needed(name)));
    let (version, description) = (needed("version"), needed("description"));
    let mut check = |line: u32, is_fine: bool, problem: Problem| {
        if line > 0 && !is_fine {
            faults.add(line, problem);
        }
    };
    check(id.0, is_id(&id.1), Problem::Id { says: quoted(&id.1) });
    check(id.0, !IDS.contains(&&*id.1), Problem::TakenId { says: quoted(&id.1) });
    for (name, (line, text)) in &labels {
        check(*line, is_label(text), Problem::Label { name });
    }
    let is_description =
        is_plain(&description.1) && !is_longer(&description.1, TEXT) && !description.1.trim().is_empty();
    check(description.0, is_description, Problem::Description);
    let parsed = Version::parse(&version.1);
    let wanted = Problem::Wanted { place: "version".to_owned(), what: Wanted::Version };
    check(version.0, parsed.is_ok(), wanted);
    let website = file.get("website").map(|node| (node.line, node.text().unwrap_or_default().to_owned()));
    if let Some((line, website)) = &website {
        check(*line, is_website(website), Problem::Website { place: "website".to_owned() });
    }
    let [name, author, license] = labels.map(|(_, (_, text))| text);
    Info {
        id: id.1,
        name,
        author,
        version: parsed.unwrap_or(Version::new(0, 0, 0)),
        description: description.1,
        license,
        website: website.map(|(_, website)| website),
    }
}

fn read_palette(node: &Node, faults: &mut Faults) -> (Option<Palette>, bool) {
    let empty = empty();
    let mut reader = Reader::new(&empty, None, faults);
    reader.enter("palette", node, |reader| {
        reader.check_names(node, &["from", "choice"]);
        let from = node.get("from").map(|from| from.text().unwrap_or_default());
        let color = from.and_then(Color::parse).filter(|color| color.a >= 1.0);
        if color.is_none() {
            let problem = match from {
                Some(from) => Problem::Code { says: quoted(from) },
                None => Problem::Missing { name: "palette.from".to_owned() },
            };
            reader.fault(node.get("from").unwrap_or(node), problem);
        }
        let has_choice =
            node.get("choice").is_some_and(|choice| reader.enter("choice", choice, |reader| reader.flag(choice)));
        (Some(Palette::of(color.unwrap_or_default())), has_choice)
    })
}

pub(crate) fn is_id(id: &str) -> bool {
    let is_allowed = |byte: u8| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-';
    ID.contains(&id.len()) && id.starts_with(|first: char| first.is_ascii_lowercase()) && id.bytes().all(is_allowed)
}

pub(crate) fn is_label(label: &str) -> bool {
    !label.trim().is_empty() && is_plain(label) && !label.contains('\n') && !is_longer(label, LABEL)
}

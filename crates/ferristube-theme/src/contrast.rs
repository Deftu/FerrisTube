use material_colors::hct::Hct;

use crate::color::Color;
use crate::fault::Problem;
use crate::palette::{GROUPS, Palette};
use crate::reader::{Ink, Reader};
use crate::tree::{Node, Value};

// From WCAG: 1.4.3 for words, and 1.4.11 for signs and controls.
const WORDS: f32 = 4.5;
const SIGNS: f32 = 3.0;
// A thumb also says by its place whether it's on.
const THUMB: f32 = 1.25;

// Nobody knows what a video shows. This stands for a dark one.
const DARK_PICTURE: u32 = 0x141414;

// What is on what. A name with a dot is a part's, the others are in `colors`.
const ROLES: &[(&str, &[&str], f32)] = &[
    ("text", &["page", "bar", "rail", "box", "box-strong", "menu", "field", "phone-card.fill"], WORDS),
    ("text", &["phone-bar.ground"], SIGNS),
    ("quiet", &["page", "bar", "rail", "box", "menu", "phone-card.fill"], WORDS),
    ("link", &["page", "box", "menu"], WORDS),
    ("error", &["page", "menu"], WORDS),
    ("on-main", &["main"], WORDS),
    ("on-soft", &["soft", "soft-strong"], WORDS),
    ("on-chosen", &["chosen"], WORDS),
    ("on-error", &["error"], WORDS),
    ("on-notice", &["notice"], WORDS),
    ("on-mark", &["mark"], SIGNS),
    ("control", &["page", "box", "menu"], SIGNS),
    ("focus", &["page", "box", "menu"], SIGNS),
    ("entry.text", &["entry.fill"], WORDS),
    ("tabs.text", &["tabs.fill"], WORDS),
    ("tabs.off", &["page"], WORDS),
    ("phone-tabs.text", &["phone-tabs.fill"], WORDS),
    ("phone-bar.text", &["phone-bar.fill"], SIGNS),
    ("field.focus-line", &["page"], SIGNS),
    ("slider.on", &["page", "menu"], SIGNS),
    ("slider.thumb", &["page", "menu"], SIGNS),
    ("tick.on", &["page", "menu"], SIGNS),
    ("tick.sign", &["tick.on"], SIGNS),
    ("switch.on.thumb", &["switch.on.fill"], THUMB),
    ("switch.off.thumb", &["switch.off.fill"], THUMB),
];

// Whose words also have to be seen for the moment of a press.
const PRESSED: [&str; 9] = [
    "button.main",
    "button.soft",
    "button.plain",
    "button.outlined",
    "button.dialog",
    "icon-button.plain",
    "chip.off",
    "chip.on",
    "menu.entry",
];

// Something would show through these.
const FULL: [&str; 7] = ["page", "bar", "rail", "menu", "notice", "menu.fill", "dialog.fill"];

struct Below {
    name: String,
    line: u32,
    color: Color,
    least: f32,
}

// One colour as it was written, with everything that it lies on.
struct Case<'a> {
    name: String,
    line: u32,
    ink: Option<(Ink<'a>, f32)>,
    color: Color,
    below: Vec<Below>,
}

#[derive(Default)]
pub(crate) struct Cases<'a>(Vec<Case<'a>>);

pub(crate) fn check_full<'a>(reader: &mut Reader<'_, 'a>, names: &'a Node, parts: &'a Node) {
    for name in FULL {
        let Some(node) = (if name.contains('.') { parts.at(name) } else { names.get(name) }) else { continue };
        if reader.color(node).a < 1.0 {
            let origin = reader.origin(name, node);
            reader.fault(node, Problem::SeenThrough { name: origin.name });
        }
    }
}

impl<'a> Cases<'a> {
    // `parts` are those of one kind of device. The same colour on another kind goes to the same case.
    pub fn collect(&mut self, reader: &mut Reader<'_, 'a>, names: &'a Node, parts: &'a Node) {
        let find = |name: &str| if name.contains('.') { parts.at(name) } else { names.get(name) };
        for (name, below, least) in ROLES {
            for below in *below {
                self.add(reader, &find, name, below, *least);
            }
        }
        for part in PRESSED {
            let text = format!("{part}.text");
            for (state, least) in [("fill", WORDS), ("hover", SIGNS), ("press", SIGNS)] {
                let below = format!("{part}.{state}");
                // Without a colour of its own, a state is too weak to hide the words.
                if state == "fill" || find(&below).is_some_and(|node| node.text().is_some()) {
                    self.add(reader, &find, &text, &below, least);
                }
            }
        }
        let played = Below { name: "a dark video".to_owned(), line: 0, color: Color::rgb(DARK_PICTURE), least: SIGNS };
        if let Some(node) = find("played") {
            self.add_to(reader, "played", node, played);
        }
    }

    fn add(
        &mut self,
        reader: &mut Reader<'_, 'a>,
        find: &impl Fn(&str) -> Option<&'a Node>,
        name: &str,
        below: &str,
        least: f32,
    ) {
        let (Some(node), Some(below_node)) = (find(name), find(below)) else { return };
        // A field also shows by its cursor that it's in use.
        if name == "field.focus-line" && matches!(node.value, Value::Null) {
            return;
        }
        let fill = reader.color(below_node);
        let origin = reader.origin(below, below_node);
        let own_grounds: &[&str] = match below {
            "phone-bar.fill" => &["phone-bar.ground"],
            "phone-card.fill" => &["phone-card.ground"],
            "box" | "box-strong" => &["page"],
            _ => &["page", "menu"],
        };
        // What is full hides the ground.
        let grounds = if fill.a < 1.0 { own_grounds } else { &own_grounds[..1] };
        for ground_name in grounds {
            let Some(ground_node) = find(ground_name) else { continue };
            let ground = reader.color(ground_node);
            let ground_origin = reader.origin(ground_name, ground_node);
            let line = if origin.line > 0 { origin.line } else { ground_origin.line };
            let name_below = if fill.is_clear() { ground_origin.name } else { origin.name.clone() };
            let below = Below { name: name_below, line, color: fill.over(ground), least };
            self.add_to(reader, name, node, below);
        }
    }

    fn add_to(&mut self, reader: &mut Reader<'_, 'a>, name: &str, node: &'a Node, below: Below) {
        let origin = reader.origin(name, node);
        match self.0.iter_mut().find(|case| case.name == origin.name && case.line == origin.line) {
            Some(case) => case.below.push(below),
            None => {
                let color = reader.color(node);
                self.0.push(Case { name: origin.name, line: origin.line, ink: origin.ink, color, below: vec![below] });
            }
        }
    }

    pub fn check(self, variant: &'static str, palette: Option<&Palette>, mut fault: impl FnMut(u32, Problem)) {
        for Case { name, line, ink, color, below } in self.0 {
            let ratio = |below: &Below| color.over(below.color).contrast(below.color);
            let faint = below.iter().filter(|below| ratio(below) < below.least);
            let worst = faint.min_by(|one, other| (ratio(one) / one.least).total_cmp(&(ratio(other) / other.least)));
            let Some(worst) = worst else { continue };
            let lines = [line, worst.line].into_iter().chain(below.iter().map(|below| below.line));
            let Some(line) = lines.into_iter().find(|line| *line > 0) else { continue };
            let places: Vec<(Color, f32)> = below.iter().map(|below| (below.color, below.least)).collect();
            let better = match (ink, palette) {
                (Some((Ink::Tone(group, tone), 1.0)), Some(palette)) => {
                    let readable =
                        |tone: &u8| palette.tone(group, *tone).is_some_and(|color| is_readable(color, &places));
                    let group = GROUPS.get(group).copied().unwrap_or_default();
                    nearest(tone).find(readable).map(|tone| format!("{group}-{tone}"))
                }
                // A colour that isn't there has no hue either.
                _ if color.is_clear() => worst.color.readable_on(&places).map(|color| color.to_string()),
                _ => color.over(worst.color).readable_on(&places).map(|color| color.to_string()),
            };
            let name = written(name);
            let problem = match better {
                Some(better) => Problem::Faint {
                    name,
                    below: written(worst.name.clone()),
                    variant,
                    ratio: ratio(worst),
                    least: worst.least,
                    better,
                },
                None => {
                    let by_light =
                        |one: &&Below, other: &&Below| one.color.luminance().total_cmp(&other.color.luminance());
                    let name_of =
                        |below: Option<&Below>| below.map(|below| written(below.name.clone())).unwrap_or_default();
                    let (light, dark) =
                        (name_of(below.iter().max_by(by_light)), name_of(below.iter().min_by(by_light)));
                    Problem::Hopeless { name, light, dark, variant }
                }
            };
            fault(line, problem);
        }
    }
}

// As all other faults say where a part is.
fn written(name: String) -> String {
    if name.contains('.') { format!("parts.{name}") } else { name }
}

fn is_readable(color: Color, places: &[(Color, f32)]) -> bool {
    places.iter().all(|(below, least)| color.contrast(*below) >= *least)
}

// Tones from the nearest to the furthest.
fn nearest(tone: u8) -> impl Iterator<Item = u8> {
    (0..=100)
        .flat_map(move |step: u8| [tone.checked_sub(step), tone.checked_add(step)])
        .flatten()
        .filter(|tone| *tone <= 100)
}

impl Color {
    // The same hue in the nearest lightness that is readable on all of these full colours, each with the contrast that
    // it needs. None if there is no such lightness.
    pub fn readable_on(self, places: &[(Self, f32)]) -> Option<Self> {
        if is_readable(self, places) {
            return Some(self);
        }
        let color = self.to_hct();
        let (hue, strength, tone) = (color.get_hue(), color.get_chroma(), color.get_tone());
        // Grey isn't quite without a hue in this system, and would come back with a tint.
        let strength = if strength < 2.5 { 0.0 } else { strength };
        let at = |tone: f64| Self::from_hct(Hct::from(hue, strength, tone));
        let steps = (1..=200).flat_map(|step| [tone - f64::from(step) / 2.0, tone + f64::from(step) / 2.0]);
        // The last step to white or black is shorter.
        let tones = steps.filter(|tone| (0.0..=100.0).contains(tone)).chain([0.0, 100.0]);
        tones.map(at).find(|color| is_readable(*color, places))
    }
}

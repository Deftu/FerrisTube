use std::collections::HashMap;

use anyhow::{Context, Result, bail, ensure};
use serde_json::{Map, Value, from_slice};
use tiny_skia::{BlendMode, FillRule, LineCap, LineJoin, MaskType};

use crate::Animation;
use crate::layers::{Content, Layer, Mask, MaskMode, Matte};
use crate::limits::{Budget, FILE, NESTING, NUMBER, RATE, SECONDS, SIDE, STOPS};
use crate::outline::{Knot, Outline};
use crate::shapes::{Brush, Item, Repeat, StarItem, StrokeItem, Trim};
use crate::value::{Ease, Key, Motion, Numbers, Place, Track};

pub fn animation(file: &[u8]) -> Result<Animation> {
    ensure!(file.len() <= FILE, "the file is too large");
    let file: Value = from_slice(file).context("the file isn't JSON")?;
    let size = size_of(&file, "w", "h")?;
    let (rate, first, last) = (need(&file, "fr")?, need(&file, "ip")?, need(&file, "op")?);
    ensure!((1.0..=RATE).contains(&rate), "its rate is {rate}");
    let frames = last - first;
    ensure!(frames >= 1.0 && frames / rate <= SECONDS, "it has {frames} pictures");
    let assets = list(&file["assets"]).iter().filter(|asset| asset["layers"].is_array());
    let assets: Vec<_> = assets.collect();
    let comps = assets.iter().enumerate().filter_map(|(index, asset)| Some((asset["id"].as_str()?, index))).collect();
    let mut reader = Reader { budget: Budget::file(), comps };
    let layers = reader.layers(&file["layers"])?;
    let comps = assets.iter().map(|asset| reader.layers(&asset["layers"])).collect::<Result<_>>()?;
    Ok(Animation { size, rate, first, frames, layers, comps })
}

fn list(value: &Value) -> &[Value] {
    value.as_array().map_or(&[], Vec::as_slice)
}

fn number(value: &Value) -> Option<f32> {
    Some((value.as_f64()? as f32).clamp(-NUMBER, NUMBER))
}

fn need(value: &Value, name: &str) -> Result<f32> {
    number(&value[name]).with_context(|| format!("it has no \"{name}\""))
}

fn is_on(value: &Value) -> bool {
    value.as_bool().unwrap_or_else(|| number(value).is_some_and(|number| number != 0.0))
}

fn size_of(value: &Value, width: &str, height: &str) -> Result<[f32; 2]> {
    let size = [need(value, width)?, need(value, height)?];
    ensure!(size.iter().all(|side| (1.0..=SIDE).contains(side)), "its size is {size:?}");
    Ok(size)
}

// A single number, or the first of some.
fn numbers(value: &Value, usual: Numbers) -> Option<Numbers> {
    let mut all = usual;
    if let Some(one) = number(value) {
        all[0] = one;
        return Some(all);
    }
    let found = value.as_array().filter(|found| !found.is_empty())?;
    for (all, found) in all.iter_mut().zip(found) {
        *all = number(found)?;
    }
    Some(all)
}

fn pairs(value: &Value) -> Option<Vec<[f32; 2]>> {
    value.as_array()?.iter().map(|pair| Some([number(&pair[0])?, number(&pair[1])?])).collect()
}

fn outline(value: &Value) -> Option<Outline> {
    // Keys have it in a list of its own.
    let value = value.get(0).unwrap_or(value);
    let (at, into, out) = (pairs(&value["v"])?, pairs(&value["i"])?, pairs(&value["o"])?);
    if into.len() != at.len() || out.len() != at.len() {
        return None;
    }
    let knots = at.into_iter().zip(into).zip(out).map(|((at, into), out)| Knot { at, into, out });
    Some(Outline { knots: knots.collect(), is_closed: is_on(&value["c"]) })
}

fn eases(key: &Map<String, Value>) -> Vec<Ease> {
    let (Some(out), Some(into)) = (key.get("o"), key.get("i")) else { return Vec::new() };
    let part = |value: &Value, index: usize| match value {
        Value::Array(all) => all.get(index).or(all.last()).and_then(number),
        one => number(one),
    };
    let count = [&out["x"], &into["x"]].map(|all| list(all).len()).into_iter().max().unwrap_or(0).clamp(1, 4);
    let ease = |index: usize| {
        let (x1, y1) = (part(&out["x"], index)?, part(&out["y"], index)?);
        let (x2, y2) = (part(&into["x"], index)?, part(&into["y"], index)?);
        Some(Ease([x1.clamp(0.0, 1.0), y1, x2.clamp(0.0, 1.0), y2]))
    };
    (0..count).map_while(ease).collect()
}

fn bend(key: &Map<String, Value>) -> Option<[[f32; 2]; 2]> {
    let handle = |name: &str| numbers(key.get(name)?, [0.0; 4]).map(|[x, y, ..]| [x, y]);
    let bend = [handle("to")?, handle("ti")?];
    (bend != [[0.0; 2]; 2]).then_some(bend)
}

struct Reader<'a> {
    budget: Budget,
    comps: HashMap<&'a str, usize>,
}

impl Reader<'_> {
    fn track<T: Clone>(
        &mut self,
        value: &Value,
        cost: impl Fn(&T) -> usize,
        read: impl Fn(&Value) -> Option<T>,
    ) -> Result<Track<T>> {
        let inside = value.get("k").unwrap_or(value);
        let keys = inside.as_array().filter(|keys| keys.first().is_some_and(|key| key.get("t").is_some()));
        let Some(keys) = keys else {
            let fixed = read(inside).context("a value can't be read")?;
            self.budget.points(cost(&fixed))?;
            return Ok(Track::Fixed(fixed));
        };
        let mut all: Vec<Key<T>> = Vec::with_capacity(keys.len());
        for (index, key) in keys.iter().enumerate() {
            let key = key.as_object().context("a key isn't one")?;
            let time = key.get("t").and_then(number).context("a key has no time")?;
            ensure!(all.last().is_none_or(|last| last.time <= time), "its keys are out of order");
            // The last one often only has a time.
            let from = match key.get("s") {
                Some(from) => read(from).context("a key can't be read")?,
                None => all.last().context("the first key has no value")?.to.clone(),
            };
            let end = key.get("e").or_else(|| keys.get(index + 1)?.get("s"));
            let to = end.map_or_else(|| Some(from.clone()), &read).context("a key can't be read")?;
            self.budget.points(cost(&from) + cost(&to))?;
            let is_held = key.get("h").is_some_and(is_on);
            all.push(Key { time, from, to, is_held, eases: eases(key), bend: bend(key) });
        }
        Ok(Track::Keys(all))
    }

    fn numbers(&mut self, value: &Value, usual: Numbers) -> Result<Track<Numbers>> {
        if value.is_null() {
            return Ok(Track::Fixed(usual));
        }
        self.track(value, |_| 1, |value| numbers(value, usual))
    }

    fn number(&mut self, value: &Value, usual: f32) -> Result<Track<Numbers>> {
        self.numbers(value, [usual, 0.0, 0.0, 0.0])
    }

    fn outline(&mut self, value: &Value) -> Result<Track<Outline>> {
        self.track(value, |outline: &Outline| outline.knots.len(), outline)
    }

    fn place(&mut self, value: &Value) -> Result<Place> {
        if is_on(&value["s"]) {
            return Ok(Place::Split([self.number(&value["x"], 0.0)?, self.number(&value["y"], 0.0)?]));
        }
        Ok(Place::Joined(self.numbers(value, [0.0; 4])?))
    }

    fn motion(&mut self, value: &Value) -> Result<Motion> {
        let turn = if value["r"].is_null() { &value["rz"] } else { &value["r"] };
        for tilt in ["rx", "ry", "or"] {
            let is_flat = matches!(self.numbers(&value[tilt], [0.0; 4])?, Track::Fixed(tilt) if tilt == [0.0; 4]);
            ensure!(is_flat, "it turns in space");
        }
        Ok(Motion {
            anchor: self.numbers(&value["a"], [0.0; 4])?,
            place: self.place(&value["p"])?,
            scale: self.numbers(&value["s"], [100.0; 4])?,
            turn: self.number(turn, 0.0)?,
            skew: self.number(&value["sk"], 0.0)?,
            skew_axis: self.number(&value["sa"], 0.0)?,
            opacity: self.number(&value["o"], 100.0)?,
        })
    }

    fn layers(&mut self, value: &Value) -> Result<Vec<Layer>> {
        let found = list(value);
        let places: HashMap<i64, usize> =
            found.iter().enumerate().filter_map(|(place, layer)| Some((layer["ind"].as_i64()?, place))).collect();
        let place = |value: &Value| value.as_i64().and_then(|index| places.get(&index).copied());
        let mut layers = Vec::with_capacity(found.len().min(64));
        for (index, layer) in found.iter().enumerate() {
            self.budget.layer()?;
            layers.push(self.layer(layer, index, &place)?);
        }
        for index in 0..layers.len() {
            let mut parent = layers[index].parent;
            for _ in 0..=layers.len() {
                parent = parent.and_then(|parent| layers[parent].parent);
            }
            ensure!(parent.is_none(), "its layers hang on each other in a circle");
            if let Some(above) = layers[index].matte.as_ref().map(|matte| matte.layer) {
                layers[above].is_matte = true;
            }
        }
        Ok(layers)
    }

    fn layer(&mut self, value: &Value, index: usize, place: &impl Fn(&Value) -> Option<usize>) -> Result<Layer> {
        let is_hidden = is_on(&value["hd"]);
        let stretch = number(&value["sr"]).unwrap_or(1.0);
        ensure!(stretch > 0.0, "a layer goes backwards");
        // What is seen of most others is for those who edit it.
        let changes_look = |effect: &&Value| {
            effect["ty"].as_u64().is_some_and(|kind| (20..=35).contains(&kind))
                && (effect["en"].is_null() || is_on(&effect["en"]))
        };
        ensure!(is_hidden || !list(&value["ef"]).iter().any(|effect| changes_look(&effect)), "it has effects");
        let content = match value["ty"].as_u64() {
            _ if is_hidden && !is_on(&value["td"]) => Content::Nothing,
            Some(0) => {
                let comp = value["refId"].as_str().and_then(|id| self.comps.get(id).copied());
                Content::Layers {
                    comp: comp.context("a layer shows something that isn't there")?,
                    size: size_of(value, "w", "h")?,
                    start: number(&value["st"]).unwrap_or(0.0),
                    stretch,
                    remap: if value["tm"].is_null() { None } else { Some(self.number(&value["tm"], 0.0)?) },
                }
            }
            Some(1) => {
                let color =
                    value["sc"].as_str().and_then(|color| u32::from_str_radix(color.strip_prefix('#')?, 16).ok());
                let [_, red, green, blue] = color.context("a plain layer has no colour")?.to_be_bytes();
                Content::Plain { size: size_of(value, "sw", "sh")?, color: [red, green, blue] }
            }
            // A null, and sound.
            Some(3 | 6) => Content::Nothing,
            Some(4) => Content::Shapes(self.items(&value["shapes"], 0)?),
            kind => bail!("it has a layer of the kind {kind:?}"),
        };
        let motion = self.motion(&value["ks"])?;
        let turns_along = is_on(&value["ao"]) && !matches!(motion.place, Place::Joined(Track::Fixed(_)));
        ensure!(!turns_along, "a layer turns along its way");
        let parent = if value["parent"].is_null() { None } else { Some(&value["parent"]) };
        let parent = parent.map(|parent| place(parent).context("a layer has no parent")).transpose()?;
        let kind = match value["tt"].as_u64().unwrap_or(0) {
            0 => None,
            1 => Some((MaskType::Alpha, false)),
            2 => Some((MaskType::Alpha, true)),
            3 => Some((MaskType::Luminance, false)),
            4 => Some((MaskType::Luminance, true)),
            kind => bail!("it has a matte of the kind {kind}"),
        };
        let matte = kind.map(|(kind, is_inverted)| {
            let layer = if value["tp"].is_null() { index.checked_sub(1) } else { place(&value["tp"]) };
            Ok::<_, anyhow::Error>(Matte { layer: layer.context("a matte isn't there")?, kind, is_inverted })
        });
        let mut masks = Vec::new();
        for mask in list(&value["masksProperties"]) {
            masks.extend(self.mask(mask)?);
        }
        Ok(Layer {
            content,
            motion,
            parent,
            span: [number(&value["ip"]).unwrap_or(-NUMBER), number(&value["op"]).unwrap_or(NUMBER)],
            is_hidden,
            is_matte: is_on(&value["td"]),
            matte: matte.transpose()?,
            masks,
            blend: blend(value["bm"].as_u64().unwrap_or(0))?,
        })
    }

    fn mask(&mut self, value: &Value) -> Result<Option<Mask>> {
        let mode = match value["mode"].as_str().unwrap_or("a") {
            "n" => return Ok(None),
            "a" => MaskMode::Add,
            "s" => MaskMode::Subtract,
            "i" => MaskMode::Intersect,
            mode => bail!("it has a mask of the kind {mode:.8}"),
        };
        let is_as_drawn = matches!(self.number(&value["x"], 0.0)?, Track::Fixed([more, ..]) if more == 0.0);
        ensure!(is_as_drawn, "it has a mask that grows");
        let (line, opacity) = (self.outline(&value["pt"])?, self.number(&value["o"], 100.0)?);
        Ok(Some(Mask { line, opacity, mode, is_inverted: is_on(&value["inv"]) }))
    }

    fn items(&mut self, value: &Value, depth: usize) -> Result<Vec<Item>> {
        ensure!(depth < NESTING, "its groups are too deep in each other");
        let mut items = Vec::new();
        for value in list(value) {
            self.budget.items(1)?;
            if !is_on(&value["hd"]) {
                items.extend(self.item(value, depth)?);
            }
        }
        Ok(items)
    }

    fn item(&mut self, value: &Value, depth: usize) -> Result<Option<Item>> {
        let is_backwards = value["d"].as_u64() == Some(3);
        Ok(Some(match value["ty"].as_str().unwrap_or_default() {
            "gr" => {
                let motion = list(&value["it"]).iter().find(|item| item["ty"] == "tr");
                let motion = self.motion(motion.unwrap_or(&Value::Null))?;
                Item::Group { items: self.items(&value["it"], depth + 1)?, motion }
            }
            // Read with its group.
            "tr" => return Ok(None),
            "sh" => Item::Line { line: self.outline(&value["ks"])?, is_backwards },
            "rc" => Item::Rect {
                place: self.place(&value["p"])?,
                size: self.numbers(&value["s"], [0.0; 4])?,
                radius: self.number(&value["r"], 0.0)?,
                is_backwards,
            },
            "el" => {
                Item::Oval { place: self.place(&value["p"])?, size: self.numbers(&value["s"], [0.0; 4])?, is_backwards }
            }
            "sr" => {
                let has_inner = value["sy"].as_u64() != Some(2);
                let inner = match has_inner {
                    true => Some([self.number(&value["ir"], 0.0)?, self.number(&value["is"], 0.0)?]),
                    false => None,
                };
                Item::Star(Box::new(StarItem {
                    place: self.place(&value["p"])?,
                    corners: self.number(&value["pt"], 0.0)?,
                    turn: self.number(&value["r"], 0.0)?,
                    radius: self.number(&value["or"], 0.0)?,
                    roundness: self.number(&value["os"], 0.0)?,
                    inner,
                    is_backwards,
                }))
            }
            "fl" | "gf" => Item::Fill {
                color: self.brush(value)?,
                opacity: self.number(&value["o"], 100.0)?,
                rule: if value["r"].as_u64() == Some(2) { FillRule::EvenOdd } else { FillRule::Winding },
            },
            "st" | "gs" => Item::Stroke(Box::new(self.stroke(value)?)),
            "tm" => Item::Trim(Box::new(Trim {
                start: self.number(&value["s"], 0.0)?,
                end: self.number(&value["e"], 100.0)?,
                offset: self.number(&value["o"], 0.0)?,
                is_joined: value["m"].as_u64() == Some(2),
            })),
            "rd" => Item::Round(self.number(&value["r"], 0.0)?),
            "rp" => Item::Repeat(Box::new(Repeat {
                copies: self.number(&value["c"], 0.0)?,
                offset: self.number(&value["o"], 0.0)?,
                motion: self.motion(&without_opacity(&value["tr"]))?,
                opacity: [self.number(&value["tr"]["so"], 100.0)?, self.number(&value["tr"]["eo"], 100.0)?],
                is_last_above: value["m"].as_u64() != Some(2),
            })),
            // All outlines are filled together here, as its first two kinds do.
            "mm" if value["mm"].as_u64().unwrap_or(1) <= 2 => return Ok(None),
            kind => bail!("it has a shape of the kind {kind:.8}"),
        }))
    }

    fn stroke(&mut self, value: &Value) -> Result<StrokeItem> {
        let (mut dashes, mut dash_offset) = (Vec::new(), Track::Fixed([0.0; 4]));
        for dash in list(&value["d"]) {
            self.budget.items(1)?;
            let length = self.number(&dash["v"], 0.0)?;
            if dash["n"] == "o" { dash_offset = length } else { dashes.push(length) }
        }
        ensure!(dashes.len() <= STOPS, "a line has too many kinds of dashes");
        Ok(StrokeItem {
            color: self.brush(value)?,
            opacity: self.number(&value["o"], 100.0)?,
            width: self.number(&value["w"], 0.0)?,
            cap: match value["lc"].as_u64() {
                Some(1) => LineCap::Butt,
                Some(3) => LineCap::Square,
                _ => LineCap::Round,
            },
            join: match value["lj"].as_u64() {
                Some(1) => LineJoin::Miter,
                Some(3) => LineJoin::Bevel,
                _ => LineJoin::Round,
            },
            miter: number(&value["ml"]).unwrap_or(4.0).max(1.0),
            dashes,
            dash_offset,
        })
    }

    fn brush(&mut self, value: &Value) -> Result<Brush> {
        if matches!(value["ty"].as_str(), Some("fl" | "st")) {
            return Ok(Brush::Plain(self.numbers(&value["c"], [0.0, 0.0, 0.0, 1.0])?));
        }
        let colors = value["g"]["p"].as_u64().and_then(|colors| usize::try_from(colors).ok()).unwrap_or(0);
        ensure!((1..=STOPS).contains(&colors), "a gradient has {colors} colours");
        let most = 2 * (STOPS * 4);
        let stops = |value: &Value| {
            let stops = value.as_array().filter(|stops| (colors * 4..=most).contains(&stops.len()))?;
            stops.iter().map(number).collect::<Option<Vec<_>>>()
        };
        let highlight = self.number(&value["h"], 0.0)?;
        let is_round = value["t"].as_u64() == Some(2);
        ensure!(!is_round || matches!(highlight, Track::Fixed([0.0, ..])), "a gradient has its light elsewhere");
        Ok(Brush::Gradient {
            is_round,
            start: self.numbers(&value["s"], [0.0; 4])?,
            end: self.numbers(&value["e"], [0.0; 4])?,
            colors,
            stops: self.track(&value["g"]["k"], |stops: &Vec<f32>| stops.len() / 4, stops)?,
        })
    }
}

// The opacity of a repeater's copies has names of its own.
fn without_opacity(value: &Value) -> Value {
    let mut value = value.clone();
    if let Some(parts) = value.as_object_mut() {
        parts.remove("o");
    }
    value
}

fn blend(kind: u64) -> Result<BlendMode> {
    use BlendMode::{
        Color, ColorBurn, ColorDodge, Darken, Difference, Exclusion, HardLight, Hue, Lighten, Luminosity, Multiply,
        Overlay, Saturation, Screen, SoftLight, SourceOver,
    };
    const KINDS: [BlendMode; 16] = [
        SourceOver, Multiply, Screen, Overlay, Darken, Lighten, ColorDodge, ColorBurn, HardLight, SoftLight,
        Difference, Exclusion, Hue, Saturation, Color, Luminosity,
    ];
    let kind = usize::try_from(kind).ok().and_then(|kind| KINDS.get(kind));
    kind.copied().context("it mixes its layers in an unknown way")
}

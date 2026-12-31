use std::io::Cursor;

use image::codecs::jpeg::JpegDecoder;
use image::codecs::png::PngDecoder;
use image::codecs::webp::WebPDecoder;
use image::{ImageDecoder, ImageFormat, guess_format};
use url::Url;

use crate::bindings::types::{Action, Card, Look, Marker, Part, Picture, Refusal};
use crate::limits::{
    ADDRESS, LABEL, MARKERS, PARTS, PICTURE, PICTURE_PIXELS, PICTURE_SIDE, ROWS, SMALL_PARTS, SMALL_ROWS, SMALL_TEXT,
    TEXT,
};
use crate::permissions::Slot;
use crate::site::is_safe;
use crate::text::{clean, is_longer};

pub type Checked = Result<(), Refusal>;

#[derive(Clone, Copy)]
pub struct Room {
    parts: usize,
    rows: usize,
    text: usize,
}

impl Room {
    pub const LARGE: Self = Self { parts: PARTS, rows: ROWS, text: TEXT };
    pub const SMALL: Self = Self { parts: SMALL_PARTS, rows: SMALL_ROWS, text: SMALL_TEXT };
}

// What the pictures of one card add up to.
#[derive(Default)]
pub struct Pictures {
    bytes: usize,
    pixels: usize,
}

// Makes a card safe to draw, or says what is wrong with it.
pub fn check(card: &mut Card, slots: &[Slot]) -> Checked {
    label(&mut card.id, "the id of a card")?;
    label(&mut card.title, "the title of a card")?;
    if card.looks.is_empty() {
        return Err(invalid("a card needs a look for at least one place"));
    }
    let mut pictures = Pictures::default();
    let mut known = Vec::new();
    for look in &mut card.looks {
        let slot = slot_of(look);
        let (parts, room) = match look {
            Look::Beside(parts) => (parts, Room::LARGE),
            Look::Corner(parts) => (parts, Room::SMALL),
        };
        if known.contains(&slot) {
            return Err(invalid("a card has two looks for the same place"));
        }
        if !slots.contains(&slot) {
            return Err(invalid(&format!("the manifest doesn't name the slot \"{}\"", slot.name())));
        }
        known.push(slot);
        check_parts(parts, room, &mut pictures)?;
    }
    Ok(())
}

pub fn slot_of(look: &Look) -> Slot {
    match look {
        Look::Beside(_) => Slot::Beside,
        Look::Corner(_) => Slot::Video,
    }
}

pub fn check_parts(parts: &mut [Part], room: Room, pictures: &mut Pictures) -> Checked {
    at_most(parts.len(), room.parts, "parts here")?;
    let mut rows = 0;
    for part in parts {
        match part {
            Part::Text(text) => words(&mut text.text, room.text, "a text")?,
            Part::Picture(picture) => check_picture(picture, pictures)?,
            Part::Rows(list) => {
                rows += list.len();
                at_most(rows, room.rows, "rows here")?;
                for row in list {
                    label(&mut row.title, "the title of a row")?;
                    row.detail.as_mut().map_or(Ok(()), |detail| label(detail, "the detail of a row"))?;
                    row.action.as_mut().map_or(Ok(()), check_action)?;
                }
            }
            Part::Progress(progress) => {
                label(&mut progress.label, "the label of a progress bar")?;
                progress.value = progress.value.filter(|value| value.is_finite()).map(|value| value.clamp(0.0, 1.0));
            }
            Part::Button(button) => {
                label(&mut button.label, "the label of a button")?;
                check_action(&mut button.action)?;
            }
            Part::Link(link) => {
                label(&mut link.label, "the label of a link")?;
                check_address(&link.address)?;
            }
        }
    }
    Ok(())
}

pub fn check_markers(markers: &mut [Marker]) -> Checked {
    at_most(markers.len(), MARKERS, "markers")?;
    for marker in markers {
        label(&mut marker.label, "the label of a marker")?;
        check_time(marker.start)?;
        if let Some(end) = marker.end {
            check_time(end)?;
            if end < marker.start {
                return Err(invalid("a marker ends before it starts"));
            }
        }
        marker.colour &= 0xff_ffff;
    }
    Ok(())
}

pub fn check_time(time: f64) -> Checked {
    if time.is_finite() && time >= 0.0 { Ok(()) } else { Err(invalid("a time has to be 0 or more seconds")) }
}

pub fn invalid(problem: &str) -> Refusal {
    Refusal::Invalid(problem.to_owned())
}

fn check_action(action: &mut Action) -> Checked {
    match action {
        // Only the extension itself reads it.
        Action::Tell(text) => at_most(text.len(), TEXT, "bytes in an action"),
        Action::GoTo(time) => check_time(*time),
        Action::Open(address) => check_address(address),
    }
}

fn check_address(address: &str) -> Checked {
    at_most(address.len(), ADDRESS, "bytes in an address")?;
    let is_usable = Url::parse(address).is_ok_and(|address| is_safe(&address));
    if is_usable { Ok(()) } else { Err(invalid("a link has to start with https://")) }
}

// A small file can unpack to a huge picture. This asks the decoders that unpack it later, so that they can't read
// another size out of it. The frames of an animation would all count, so there are none.
fn check_picture(picture: &mut Picture, all: &mut Pictures) -> Checked {
    all.bytes += picture.data.len();
    at_most(all.bytes, PICTURE, "bytes of pictures in a card")?;
    words(&mut picture.description, TEXT, "the description of a picture")?;
    let data = Cursor::new(&*picture.data);
    let read = match guess_format(&picture.data) {
        Ok(ImageFormat::Png) => PngDecoder::new(data).and_then(|png| Ok((png.dimensions(), png.is_apng()?))),
        Ok(ImageFormat::Jpeg) => JpegDecoder::new(data).map(|jpeg| (jpeg.dimensions(), false)),
        Ok(ImageFormat::WebP) => WebPDecoder::new(data).map(|webp| (webp.dimensions(), webp.has_animation())),
        _ => return Err(invalid("a picture has to be PNG, JPEG or WebP")),
    };
    let ((width, height), is_animated) = read.map_err(|_| invalid("a picture is damaged"))?;
    if is_animated {
        return Err(invalid("a picture can't be animated"));
    }
    let (width, height) = (width as usize, height as usize);
    at_most(width.max(height), PICTURE_SIDE, "pixels on a side of a picture")?;
    all.pixels += width * height;
    at_most(all.pixels, PICTURE_PIXELS, "pixels of pictures in a card")
}

pub fn label(text: &mut String, what: &str) -> Checked {
    if text.contains('\n') {
        *text = text.replace('\n', " ");
    }
    words(text, LABEL, what)
}

fn words(text: &mut String, most: usize, what: &str) -> Checked {
    clean(text);
    if is_longer(text, most) {
        return Err(Refusal::TooBig(format!("{what} can have {most} characters")));
    }
    Ok(())
}

pub fn at_most(number: usize, most: usize, what: &str) -> Checked {
    if number > most { Err(Refusal::TooBig(format!("{most} is the most {what}"))) } else { Ok(()) }
}

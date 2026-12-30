use crate::bindings::types::{Area, Refusal, Spot};
use crate::cards::{Checked, Pictures, Room, at_most, check_parts, check_time, invalid, label};
use crate::limits::{SPOT_SHARE, SPOTS, WAYPOINTS};

// What adding up shares can be off by.
const SLACK: f64 = 1e-6;

pub fn check(spots: &mut [Spot]) -> Checked {
    at_most(spots.len(), SPOTS, "spots")?;
    at_most(spots.iter().map(|spot| spot.path.len()).sum(), WAYPOINTS, "places of spots")?;
    // For all of them, because they are kept together.
    let mut pictures = Pictures::default();
    for spot in spots {
        label(&mut spot.id, "the id of a spot")?;
        label(&mut spot.title, "the title of a spot")?;
        check_parts(&mut spot.parts, Room::SMALL, &mut pictures)?;
        if spot.path.is_empty() {
            return Err(invalid("a spot needs at least one place"));
        }
        for waypoint in &mut spot.path {
            check_time(waypoint.time)?;
            check_area(&mut waypoint.area)?;
        }
        if !spot.path.is_sorted_by(|one, next| one.time < next.time) {
            return Err(invalid("the places of a spot have to be in order of time"));
        }
    }
    Ok(())
}

fn check_area(area: &mut Area) -> Result<(), Refusal> {
    let Area { x, y, width, height } = *area;
    let fits = |start: f64, length: f64| start >= -SLACK && length > 0.0 && start + length <= 1.0 + SLACK;
    // Also false for what isn't a number.
    if !(fits(x, width) && fits(y, height)) {
        return Err(invalid("a spot has to be inside the picture, with shares from 0 to 1"));
    }
    if width * height > SPOT_SHARE + SLACK {
        return Err(invalid("a spot can cover a quarter of the picture at most"));
    }
    (area.x, area.y) = (x.max(0.0), y.max(0.0));
    Ok(())
}

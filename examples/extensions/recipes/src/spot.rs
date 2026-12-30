use crate::ferristube::extension::types::{Area, Part, Spot, Text, TextStyle, Waypoint};
use crate::ferristube::extension::{log, spots};

pub fn place() {
    let at = |time: f64, x: f64| Waypoint { time, area: Area { x, y: 0.2, width: 0.13, height: 0.36 } };
    let text = "It crosses the lake in 30 seconds, and then it comes back.".to_owned();
    let balloon = Spot {
        id: "balloon".to_owned(),
        title: "The balloon".to_owned(),
        parts: vec![Part::Text(Text { text, style: TextStyle::Normal })],
        // The whole way at once. FerrisTube moves the spot evenly from each place to the next.
        path: vec![at(0.0, 0.085), at(30.0, 0.785), at(60.0, 0.085), at(90.0, 0.785), at(119.0, 0.108)],
    };
    if let Err(refusal) = spots::set(&[balloon]) {
        log::write(&format!("The spot wasn't placed: {refusal:?}"));
    }
}

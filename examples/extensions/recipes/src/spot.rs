use crate::ferristube::extension::types::{Area, Part, Spot, Text, TextStyle, Waypoint};
use crate::ferristube::extension::{log, spots};

pub fn place() {
    let at = |time: f64, x: f64, y: f64, width: f64, height: f64| {
        let area = Area { x, y, width, height };
        Waypoint { time, area }
    };
    let text = "It's a cable ferry. It pulls itself across the water along a cable.".to_owned();
    let ferry = Spot {
        id: "ferry".to_owned(),
        title: "The ferry".to_owned(),
        parts: vec![Part::Text(Text { text, style: TextStyle::Normal })],
        // The whole way at once. FerrisTube moves the spot evenly from each place to the next, and changes its
        // size on the way. The ferry gets bigger, as it comes closer.
        path: vec![
            at(104.0, 0.595, 0.425, 0.115, 0.155),
            at(120.0, 0.535, 0.41, 0.145, 0.19),
            at(136.0, 0.47, 0.395, 0.195, 0.225),
            at(152.0, 0.375, 0.36, 0.25, 0.3),
            at(168.0, 0.21, 0.325, 0.375, 0.36),
        ],
    };
    if let Err(refusal) = spots::set(&[ferry]) {
        log::write(&format!("The spot wasn't placed: {refusal:?}"));
    }
}

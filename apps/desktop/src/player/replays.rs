use std::cell::RefCell;

use ferristube_innertube::MostReplayed;
use gpui::{Bounds, Path, PathBuilder, Pixels, SharedString, Window, linear_color_stop, linear_gradient, point, px};

use crate::theme::white;

const STROKE: f32 = 1.0;
// How far a point pulls the curve towards the line between its neighbours.
const SMOOTHING: f32 = 0.2;
// Keeps a line where nobody went back to.
const LOWEST: f32 = 0.05;

pub struct Replays {
    data: MostReplayed,
    labels: Vec<SharedString>,
    graph: RefCell<Option<Graph>>,
}

struct Graph {
    bounds: Bounds<Pixels>,
    duration: f64,
    area: Path,
    line: Path,
}

impl Replays {
    pub fn new(data: MostReplayed) -> Self {
        let labels = data.peaks.iter().map(|peak| peak.label.clone().into()).collect();
        Self { data, labels, graph: RefCell::default() }
    }

    pub fn peak(&self) -> Option<f64> {
        self.data.peak()
    }

    pub fn label_at(&self, position: f64) -> Option<SharedString> {
        let index = self.data.peaks.iter().position(|peak| (peak.start..=peak.end).contains(&position))?;
        self.labels.get(index).cloned()
    }

    pub fn paint(&self, bounds: Bounds<Pixels>, duration: f64, window: &mut Window) {
        let mut graph = self.graph.borrow_mut();
        if graph.as_ref().is_none_or(|graph| graph.bounds != bounds || graph.duration != duration) {
            *graph = self
                .trace(bounds, duration)
                .inspect_err(|error| log::warn!("the graph can't be drawn: {error:#}"))
                .ok()
                .map(|(area, line)| Graph { bounds, duration, area, line });
        }
        let Some(Graph { area, line, .. }) = &*graph else { return };
        // The gradient spans the path, which only a full peak makes as tall as the graph.
        let top = self.data.points.iter().map(|point| point.intensity).fold(LOWEST, f32::max).min(1.0);
        let fade = linear_gradient(180.0, linear_color_stop(white(top), 0.0), linear_color_stop(white(0.0), 1.0));
        window.paint_path(area.clone(), fade);
        window.paint_path(line.clone(), white(1.0));
    }

    fn trace(&self, bounds: Bounds<Pixels>, duration: f64) -> anyhow::Result<(Path, Path)> {
        let at = |time: f64, intensity: f32| {
            let x = bounds.left() + bounds.size.width * (time / duration).clamp(0.0, 1.0) as f32;
            point(x, bounds.bottom() - bounds.size.height * intensity.clamp(LOWEST, 1.0))
        };
        let points = &self.data.points;
        let first = points.first().map(|part| at(0.0, part.intensity));
        let last = points.last().map(|part| at(duration, part.intensity));
        let middles = points.iter().map(|part| at(part.start + part.length / 2.0, part.intensity));
        let tops: Vec<_> = first.into_iter().chain(middles).chain(last).collect();
        let (mut area, mut line) = (PathBuilder::fill(), PathBuilder::stroke(px(STROKE)));
        area.move_to(bounds.bottom_left());
        for (index, &to) in tops.iter().enumerate() {
            let Some(from) = index.checked_sub(1).and_then(|index| tops.get(index)).copied() else {
                area.line_to(to);
                line.move_to(to);
                continue;
            };
            let before = index.checked_sub(2).and_then(|index| tops.get(index)).copied().unwrap_or(from);
            let after = tops.get(index + 1).copied().unwrap_or(to);
            let (leave, arrive) = (from + (to - before) * SMOOTHING, to - (after - from) * SMOOTHING);
            area.cubic_bezier_to(to, leave, arrive);
            line.cubic_bezier_to(to, leave, arrive);
        }
        area.line_to(bounds.bottom_right());
        area.close();
        Ok((area.build()?, line.build()?))
    }
}

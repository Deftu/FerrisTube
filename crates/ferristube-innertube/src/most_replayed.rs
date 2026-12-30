use serde_json::Value;

use crate::json::{array, find_all, number, text};

const MAX_POINTS: usize = 1000;
const MAX_PEAKS: usize = 20;

// How often each part of the video was watched again.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MostReplayed {
    pub points: Vec<ReplayPoint>,
    // The parts that YouTube marks, in the video's order.
    pub peaks: Vec<ReplayPeak>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ReplayPoint {
    pub start: f64,
    pub length: f64,
    // From 0 to 1.
    pub intensity: f32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ReplayPeak {
    // Where to jump to.
    pub time: f64,
    // The label is shown while the pointer is between these.
    pub start: f64,
    pub end: f64,
    // "Most replayed", in the person's language.
    pub label: String,
}

impl MostReplayed {
    pub(crate) fn read(response: &Value) -> Option<Self> {
        let video_id = &response["currentVideoEndpoint"]["watchEndpoint"]["videoId"];
        let mut lists = Vec::new();
        find_all(&response["frameworkUpdates"], "macroMarkersListEntity", &mut lists);
        let list = lists.into_iter().find(|list| {
            let is_other =
                video_id.is_string() && list["externalVideoId"].is_string() && list["externalVideoId"] != *video_id;
            !is_other && list["markersList"]["markerType"] == "MARKER_TYPE_HEATMAP"
        })?;
        let list = &list["markersList"];
        let mut points: Vec<_> =
            array(&list["markers"]).iter().take(MAX_POINTS).filter_map(ReplayPoint::read).collect();
        points.sort_by(|a, b| a.start.total_cmp(&b.start));
        let mut peaks: Vec<_> = array(&list["markersDecoration"]["timedMarkerDecorations"])
            .iter()
            .take(MAX_PEAKS)
            .filter_map(ReplayPeak::read)
            .collect();
        peaks.sort_by(|a, b| a.time.total_cmp(&b.time));
        (!points.is_empty()).then_some(Self { points, peaks })
    }

    // The time of the most replayed part. Nearly everyone sees the start, so it only counts if YouTube says so.
    pub fn peak(&self) -> Option<f64> {
        let highest = |times: &mut dyn Iterator<Item = (f64, f32)>| {
            times.reduce(|best, next| if next.1 > best.1 { next } else { best }).map(|(time, _)| time)
        };
        highest(&mut self.peaks.iter().map(|peak| (peak.time, self.intensity_at(peak.time))))
            .or_else(|| highest(&mut self.points.iter().skip(1).map(|point| (point.start, point.intensity))))
    }

    pub fn intensity_at(&self, time: f64) -> f32 {
        let after = self.points.partition_point(|point| point.start <= time);
        after.checked_sub(1).and_then(|index| self.points.get(index)).map_or(0.0, |point| point.intensity)
    }
}

impl ReplayPoint {
    #[expect(clippy::cast_possible_truncation, reason = "a share needs no more precision")]
    fn read(marker: &Value) -> Option<Self> {
        Some(Self {
            start: seconds(&marker["startMillis"])?,
            length: seconds(&marker["durationMillis"])?,
            intensity: number(&marker["intensityScoreNormalized"]).filter(|score| score.is_finite())?.clamp(0.0, 1.0)
                as f32,
        })
    }
}

impl ReplayPeak {
    fn read(decoration: &Value) -> Option<Self> {
        let time = seconds(&decoration["decorationTimeMillis"])?;
        Some(Self {
            time,
            start: seconds(&decoration["visibleTimeRangeStartMillis"]).unwrap_or(time),
            end: seconds(&decoration["visibleTimeRangeEndMillis"]).unwrap_or(time),
            label: text(&decoration["label"])?,
        })
    }
}

fn seconds(millis: &Value) -> Option<f64> {
    number(millis).filter(|millis| millis.is_finite() && *millis >= 0.0).map(|millis| millis / 1000.0)
}

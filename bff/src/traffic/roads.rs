use super::{
    Cache,
    geometry::{Point, decode, near},
    read_json,
};
use crate::entur::notices::seconds;
use chrono::DateTime;
use kyss_shared::{JourneyResult, RoadReport, TransportMode};
use serde::Deserialize;
use std::{sync::Arc, time::Duration};
use tokio::task::JoinSet;

const WFS: &str = "https://ogckart-sn1.atlas.vegvesen.no/datex_3_1/ows?service=WFS&version=1.0.0&request=GetFeature&typeName=datex_3_1%3ASituationSimple&maxFeatures=200&outputFormat=application%2Fjson&srsName=EPSG:4326";

// Fixed, overlapping public areas. Neither the route nor the searched stops leave Kyss.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct Cell(i32, i32);
impl Cell {
    fn norway([lon, lat]: Point) -> Option<Self> {
        ((4.0..=31.5).contains(&lon) && (57.8..=71.3).contains(&lat))
            .then_some(Self((lon * 5.).floor() as i32, (lat * 10.).floor() as i32))
    }
    fn bbox(self) -> String {
        let (x, y) = (f64::from(self.0) / 5., f64::from(self.1) / 10.);
        format!(
            "{:.3},{:.3},{:.3},{:.3},EPSG:4326",
            x - 0.002,
            y - 0.001,
            x + 0.202,
            y + 0.101
        )
    }
}

#[derive(Deserialize)]
struct Collection {
    features: Vec<serde_json::Value>,
}
#[derive(Deserialize)]
struct Feature {
    geometry: Shape,
    properties: Properties,
}
#[derive(Deserialize)]
#[serde(tag = "type", content = "coordinates")]
enum Shape {
    Point(Point),
    LineString(Vec<Point>),
    MultiLineString(Vec<Vec<Point>>),
}
impl Shape {
    fn close(&self, path: &[Point], budget: &mut usize) -> bool {
        match self {
            Shape::Point(p) => near(path, &[*p], budget),
            Shape::LineString(l) => near(path, l, budget),
            Shape::MultiLineString(lines) => lines.iter().any(|l| near(path, l, budget)),
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Properties {
    is_main_record: bool,
    situation_type: String,
    location_description: String,
    description: String,
    start_time: String,
    end_time: Option<String>,
    active_periods: Option<String>,
    num_periods: Option<usize>,
}

fn instant(s: &str) -> Option<i64> {
    DateTime::parse_from_str(s, "%Y-%m-%dT%H:%M:%S%.f%z")
        .ok()
        .map(|d| d.timestamp())
        .or_else(|| seconds(s))
}
impl Properties {
    fn applies(&self, start: i64, end: i64) -> bool {
        if !self.is_main_record
            || self.location_description.is_empty()
            || self.description.is_empty()
            || !matches!(
                self.situation_type.as_str(),
                "MaintenanceWorks"
                    | "ConstructionWorks"
                    | "Accident"
                    | "RoadOrCarriagewayOrLaneManagement"
                    | "ReroutingManagement"
                    | "AbnormalTraffic"
                    | "Obstruction"
                    | "GeneralObstruction"
                    | "VehicleObstruction"
                    | "EnvironmentalObstruction"
                    | "PoorRoadInfrastructure"
            )
        {
            return false;
        }
        let overlaps = |a: &str, b: Option<&str>| {
            instant(a).is_some_and(|t| t <= end)
                && b.is_none_or(|s| instant(s).is_some_and(|t| t > start))
        };
        if !overlaps(&self.start_time, self.end_time.as_deref()) {
            return false;
        }
        let periods = self.active_periods.as_deref().unwrap_or_default();
        if periods.is_empty() {
            return self.num_periods.unwrap_or_default() == 0;
        }
        periods
            .split('[')
            .filter_map(|p| p.strip_suffix(']')?.split_once(','))
            .any(|(a, b)| overlaps(a, Some(b)))
    }
}

#[derive(Clone)]
pub struct Roads {
    client: reqwest::Client,
    cache: Arc<Cache<Cell, Vec<Feature>>>,
}
impl Roads {
    pub fn new() -> Self {
        Self {
            client: reqwest::Client::new(),
            cache: Arc::new(Cache::new(240, 16, 4)),
        }
    }
    async fn fetch(&self, cell: Cell) -> Option<Arc<Vec<Feature>>> {
        self.cache
            .get(cell, async {
                let reply: Collection = read_json(
                    self.client
                        .get(format!("{WFS}&bbox={}", cell.bbox()))
                        .header("User-Agent", "kyss-app")
                        .timeout(Duration::from_millis(1100)),
                )
                .await?;
                Some(
                    reply
                        .features
                        .into_iter()
                        .filter_map(|f| serde_json::from_value::<Feature>(f).ok())
                        .filter(|f| f.properties.is_main_record)
                        .take(200)
                        .collect(),
                )
            })
            .await
    }

    pub async fn enrich(&self, result: &mut JourneyResult) {
        let mut work = Vec::new();
        let mut cells = Vec::new();
        for leg in result
            .trip_patterns
            .iter_mut()
            .flat_map(|p| &mut p.legs)
            .filter(|l| !l.cancelled && matches!(l.mode, TransportMode::Bus | TransportMode::Coach))
            .take(12)
        {
            let Some(path) = leg.polyline.as_deref().and_then(decode) else {
                continue;
            };
            let Some((start, end)) = seconds(&leg.expected_start).zip(seconds(&leg.expected_end))
            else {
                continue;
            };
            for cell in path.iter().copied().filter_map(Cell::norway) {
                if cells.len() == 4 {
                    break;
                }
                if !cells.contains(&cell) {
                    cells.push(cell)
                }
            }
            work.push((leg, path, start, end));
        }
        let mut pending = JoinSet::new();
        for (order, cell) in cells.into_iter().enumerate() {
            let source = self.clone();
            pending.spawn(async move { (order, source.fetch(cell).await) });
        }
        let mut reports = Vec::new();
        while let Some(response) = pending.join_next().await {
            if let Ok((order, Some(group))) = response {
                reports.push((order, group))
            }
        }
        // Match in journey order regardless of which tile completed first.
        reports.sort_by_key(|(order, _)| *order);
        let mut features = Vec::new();
        for (order, group) in &reports {
            for f in group.iter() {
                features.push((order, f))
            }
        }
        features.sort_by_key(|(order, f)| {
            (
                *order,
                &f.properties.location_description,
                &f.properties.description,
            )
        });
        let mut budget = 1_500_000;
        for (leg, path, start, end) in work {
            for (_, feature) in &features {
                let p = &feature.properties;
                if budget == 0 || leg.roads.len() == 2 {
                    break;
                }
                if !p.applies(start, end) || !feature.geometry.close(&path, &mut budget) {
                    continue;
                }
                let report = RoadReport {
                    location: p.location_description.chars().take(210).collect(),
                    description: p.description.replace('|', " ").chars().take(460).collect(),
                };
                if !leg.roads.contains(&report) {
                    leg.roads.push(report)
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn respects_disjoint_local_work_periods_and_utc_offsets() {
        let p:Properties=serde_json::from_value(serde_json::json!({
            "isMainRecord":true,"situationType":"MaintenanceWorks","locationDescription":"Fv. 562","description":"Vegarbeid",
            "startTime":"2026-12-01T09:00:00+0100","endTime":"2026-12-31T23:00:00+0100",
            "activePeriods":"[2026-12-15T08:00:00+0100,2026-12-15T10:00:00+0100][2026-12-15T12:00:00+0100,2026-12-15T13:00:00+0100]"
        })).unwrap();
        let at = |h| seconds(&format!("2026-12-15T{h:02}:00:00Z")).unwrap();
        assert!(p.applies(at(7), at(8)));
        assert!(!p.applies(at(9), at(10)));
        assert!(p.applies(at(10), at(12)));
        assert!(!p.applies(at(12), at(13)));
        assert!(Cell::norway([-0.1, 51.5]).is_none());
        assert!(Cell::norway([23.7, 38.]).is_none());
    }
}

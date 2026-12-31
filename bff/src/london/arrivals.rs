use super::{London, time, valid};
use axum::http::StatusCode;
use chrono::{DateTime, Utc};
use kyss_shared::london::{Arrival, Board, LINE, LondonLine, STOP};
use serde::Deserialize;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use tokio::task::JoinSet;

pub(super) struct Station {
    name: String,
    ids: Vec<String>,
    partial: bool,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Node {
    naptan_id: String,
    common_name: String,
    stop_type: String,
    #[serde(default)]
    children: Vec<Node>,
}
impl Node {
    fn station(&self, requested: &str) -> Station {
        let mut ids = vec![];
        // A bus group or a HUB has no predictions of its own. Use stations
        // for rail and the individual lettered bays for buses.
        if self.naptan_id != requested && !requested.starts_with("HUB") {
            ids.push(requested.to_owned())
        } else {
            self.collect(&mut ids);
        }
        if ids.is_empty() {
            ids.push(requested.to_owned())
        }
        ids.sort_by_key(|id| match id.as_bytes().get(..2) {
            Some(b"94") => 0,
            Some(b"91") => 2,
            _ => 1,
        });
        ids.dedup();
        let partial = ids.len() > 6;
        ids.truncate(6);
        Station {
            name: self.common_name.clone(),
            ids,
            partial,
        }
    }
    fn collect(&self, ids: &mut Vec<String>) {
        if self.stop_type.ends_with("Station") && !self.stop_type.contains("Bus")
            || self.stop_type == "NaptanPublicBusCoachTram"
            || self.stop_type == "NaptanFerryPort"
        {
            if valid(&self.naptan_id) {
                ids.push(self.naptan_id.clone())
            }
        } else {
            for child in &self.children {
                child.collect(ids)
            }
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Prediction {
    naptan_id: String,
    station_name: String,
    line_id: String,
    line_name: String,
    platform_name: Option<String>,
    destination_name: Option<String>,
    towards: Option<String>,
    current_location: Option<String>,
    expected_arrival: String,
    timestamp: Option<String>,
    time_to_live: Option<String>,
    vehicle_id: Option<String>,
    trip_id: Option<String>,
    direction: Option<String>,
}

impl Prediction {
    fn vehicle(&self) -> Option<String> {
        let id = self
            .vehicle_id
            .as_deref()
            .filter(|v| valid(v) && *v != "000" && *v != "0")?;
        let trip = self.trip_id.as_deref().filter(|v| valid(v)).unwrap_or("-");
        let direction = self
            .direction
            .as_deref()
            .filter(|v| valid(v))
            .unwrap_or("-");
        Some(format!("{id}:{}:{trip}:{direction}", self.line_id))
    }
    fn arrival(&self, now: i64, window: i64) -> Option<(i64, Arrival)> {
        let ts = DateTime::parse_from_rfc3339(&self.expected_arrival)
            .ok()?
            .timestamp();
        if !(0..=window).contains(&(ts - now)) || !valid(&self.line_id) || !valid(&self.naptan_id) {
            return None;
        }
        let towards = self
            .destination_name
            .as_deref()
            .filter(|s| !s.is_empty())
            .or(self.towards.as_deref())
            .unwrap_or(&self.station_name);
        Some((
            ts,
            Arrival {
                name: self.station_name.clone(),
                stop: format!("{STOP}{}", self.naptan_id),
                line: format!("{LINE}{}", self.line_id),
                code: self.line_name.clone(),
                towards: towards.into(),
                expected: time(&self.expected_arrival)?,
                platform: self
                    .platform_name
                    .clone()
                    .filter(|s| !s.starts_with("->") && !s.trim().eq_ignore_ascii_case("null"))
                    .unwrap_or_default(),
                location: self.current_location.clone().unwrap_or_default(),
                vehicle: self.vehicle(),
            },
        ))
    }
}

fn ordered(mut rows: Vec<(i64, Arrival)>) -> Vec<Arrival> {
    rows.sort_by_key(|(time, _)| *time);
    let mut seen = HashSet::new();
    rows.into_iter()
        .map(|(_, r)| r)
        .filter(|r| {
            seen.insert((
                r.stop.clone(),
                r.line.clone(),
                r.vehicle.clone(),
                r.expected.clone(),
                r.towards.clone(),
            ))
        })
        .collect()
}

// Independent ETA updates can put adjacent stops in the wrong order.
// Only use a line when every visit occurs once and all matching branches
// agree. A loop, diversion or ambiguous direction keeps the original list.
fn order_by_route(arrivals: &mut [Arrival], line: &LondonLine) {
    let visits = arrivals
        .iter()
        .map(|r| r.stop.as_str())
        .collect::<HashSet<_>>();
    if visits.len() != arrivals.len() {
        return;
    }
    let mut matches = line.routes.iter().filter_map(|r| {
        let stops = r
            .stops
            .iter()
            .map(|p| p.id.as_str())
            .filter(|id| visits.contains(id))
            .collect::<Vec<_>>();
        (stops.len() == visits.len() && stops.iter().copied().collect::<HashSet<_>>() == visits)
            .then_some(stops)
    });
    let Some(stops) = matches.next() else {
        return;
    };
    if matches.any(|order| order != stops) {
        return;
    }
    let indices = stops
        .into_iter()
        .enumerate()
        .map(|(i, id)| (id, i))
        .collect::<HashMap<_, _>>();
    arrivals.sort_by_key(|r| indices[r.stop.as_str()]);
}

impl London {
    async fn predictions(&self, path: String) -> Option<Arc<Vec<Prediction>>> {
        self.arrivals
            .get(path.clone(), self.fetch(&path, &[]))
            .await
    }
    pub(super) async fn board(self: &Arc<Self>, id: &str) -> Option<Board> {
        let place = self
            .places
            .get(id.into(), async {
                let node: Node = self
                    .fetch(
                        &format!("StopPoint/{id}"),
                        &[("includeCrowdingData", "false")],
                    )
                    .await?;
                Some(node.station(id))
            })
            .await?;
        let mut jobs = JoinSet::new();
        for point in &place.ids {
            let client = self.clone();
            let path = format!("StopPoint/{point}/Arrivals");
            jobs.spawn(async move { client.predictions(path).await });
        }
        let mut successes = 0;
        let mut rows = vec![];
        let now = Utc::now().timestamp();
        while let Some(job) = jobs.join_next().await {
            if let Ok(Some(list)) = job {
                successes += 1;
                rows.extend(list.iter().filter_map(|r| r.arrival(now, 900)));
            }
        }
        (successes > 0).then(|| Board {
            name: place.name.clone(),
            arrivals: ordered(rows),
            estimate: None,
            partial: place.partial || successes < place.ids.len(),
        })
    }
    pub(super) async fn vehicle(&self, key: &str, map: bool) -> Result<Board, StatusCode> {
        let parts = key.split(':').collect::<Vec<_>>();
        if parts.len() != 4 || !parts.iter().all(|s| valid(s)) {
            return Err(StatusCode::BAD_REQUEST);
        }
        let list = self
            .predictions(format!("Vehicle/{}/Arrivals", parts[0]))
            .await
            .ok_or(StatusCode::BAD_GATEWAY)?;
        let now = Utc::now().timestamp();
        // Tube train numbers can be reused concurrently on several lines.
        let rows = list
            .iter()
            .filter(|p| p.vehicle().as_deref() == Some(key))
            .filter_map(|r| r.arrival(now, 3600))
            .collect();
        let mut arrivals = ordered(rows);
        let mut estimate = None;
        if arrivals.len() >= 2
            && arrivals.iter().all(|a| a.stop.starts_with("TFL:Stop:4900"))
            && let Ok(Some(line)) =
                tokio::time::timeout(std::time::Duration::from_secs(2), self.line(parts[1])).await
        {
            order_by_route(&mut arrivals, &line);
            if map
                && let Some(first) = arrivals.first()
                && let Some(report) = list.iter().find(|p| {
                    p.vehicle().as_deref() == Some(key)
                        && first.stop.strip_prefix(STOP) == Some(p.naptan_id.as_str())
                })
            {
                let millis = |s: &str| {
                    DateTime::parse_from_rfc3339(s)
                        .ok()
                        .map(|t| t.timestamp_millis())
                };
                if let Some(generated) = report.timestamp.as_deref().and_then(millis) {
                    estimate = super::estimate::forecast(
                        &line,
                        &arrivals,
                        generated,
                        report.time_to_live.as_deref().and_then(millis),
                        Utc::now().timestamp_millis(),
                    );
                }
            }
        }
        Ok(Board {
            name: arrivals
                .first()
                .map(|r| r.towards.clone())
                .unwrap_or_default(),
            arrivals,
            partial: false,
            estimate,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bus_order_preserves_estimates_and_rejects_ambiguous_branches() {
        use kyss_shared::{london::Route, transit::Place};
        let branch = |ids: [&str; 3]| Route {
            name: String::new(),
            path: None,
            stops: ids
                .iter()
                .map(|id| Place {
                    id: (*id).into(),
                    name: String::new(),
                    point: [0., 0.],
                })
                .collect(),
        };
        let mut line = LondonLine {
            code: "1".into(),
            routes: vec![branch(["A", "B", "C"]), branch(["A", "C", "B"])],
        };
        let mut rows =
            [("A", "12:00"), ("C", "12:04"), ("B", "12:05")].map(|(stop, expected)| Arrival {
                stop: stop.into(),
                expected: expected.into(),
                name: String::new(),
                line: String::new(),
                code: String::new(),
                towards: String::new(),
                platform: String::new(),
                location: String::new(),
                vehicle: None,
            });
        order_by_route(&mut rows, &line);
        assert_eq!(rows[1].stop, "C");
        line.routes.pop();
        order_by_route(&mut rows, &line);
        assert_eq!(rows[1].stop, "B");
        assert_eq!(rows[1].expected, "12:05");
    }
    #[test]
    fn group_uses_rail_station_and_real_bus_bays() {
        let node:Node=serde_json::from_value(serde_json::json!({"naptanId":"HUBWAT","commonName":"Waterloo","stopType":"TransportInterchange","children":[
            {"naptanId":"490G11","commonName":"Bus","stopType":"NaptanOnstreetBusCoachStopPair","children":[
                {"naptanId":"490011A","commonName":"Bus","stopType":"NaptanPublicBusCoachTram"}]},
            {"naptanId":"940GZZLUWLO","commonName":"Tube","stopType":"NaptanMetroStation"}]})).unwrap();
        assert_eq!(node.station("HUBWAT").ids, ["940GZZLUWLO", "490011A"]);
    }
    #[test]
    fn predictions_are_scoped_and_expire() {
        let p:Prediction=serde_json::from_value(serde_json::json!({"lineId":"jubilee","lineName":"Jubilee","naptanId":"940GZZLUWLO","stationName":"Waterloo","vehicleId":"202","platformName":"null","direction":"inbound","expectedArrival":"2026-07-02T12:00:00Z"})).unwrap();
        let now = DateTime::parse_from_rfc3339(&p.expected_arrival)
            .unwrap()
            .timestamp();
        assert!(p.arrival(now, 900).unwrap().1.platform.is_empty());
        assert_eq!(p.vehicle().as_deref(), Some("202:jubilee:-:inbound"));
        assert!(p.arrival(now - 901, 900).is_none());
        assert!(p.arrival(now + 1, 900).is_none());
        assert!(
            p.arrival(now - 900, 900)
                .unwrap()
                .1
                .expected
                .contains("13:00")
        );
    }
}

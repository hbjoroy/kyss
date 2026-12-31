use super::{London, UK, stop_id, time, valid};
use axum::http::StatusCode;
use chrono::{DateTime, Duration, Utc};
use kyss_shared::{
    Boarding, IntermediateStop, JourneyOrigin, JourneyRequest, JourneyResult, Leg, LineSummary,
    Notice, TransportMode, TripPattern,
    london::{LINE, STOP},
};
use serde_json::Value;

pub(super) type Key = (String, String, String, bool, bool);

impl London {
    pub async fn plan(&self, req: JourneyRequest) -> Result<JourneyResult, StatusCode> {
        let resolve = |s: &str| {
            if let Some(address) = s.strip_prefix(kyss_shared::london::ADDRESS) {
                return super::address::resolve(address);
            }
            let (id, ics) = stop_id(s)?;
            // A hub mnemonic used as a free-text destination can match a hotel!
            // TfL uses its numeric interchange ID for the journey planner.
            if id.starts_with("HUB") && ics.is_none() {
                return None;
            }
            Some(ics.unwrap_or(id).to_owned())
        };
        let from = match &req.from {
            JourneyOrigin::Stop(id) => resolve(id).ok_or(StatusCode::BAD_REQUEST)?,
            JourneyOrigin::Position(p) => format!("{:.5},{:.5}", p.latitude, p.longitude),
        };
        let to = resolve(&req.to).ok_or(StatusCode::BAD_REQUEST)?;
        if from == to {
            return Err(StatusCode::BAD_REQUEST);
        }
        let start = match &req.date_time {
            Some(s) => DateTime::parse_from_rfc3339(s)
                .map_err(|_| StatusCode::BAD_REQUEST)?
                .with_timezone(&UK),
            None => (Utc::now() + Duration::seconds(59)).with_timezone(&UK),
        };
        let date = start.format("%Y%m%d").to_string();
        let clock = start.format("%H%M").to_string();
        let query = async {
            let mut params = vec![
                ("date", date.as_str()),
                ("time", clock.as_str()),
                ("timeIs", "departing"),
                ("useRealTimeLiveArrivals", "true"),
                ("calcOneDirection", "true"),
                ("alternativeWalking", "false"),
                ("includeAlternativeRoutes", "true"),
                ("applyHtmlMarkup", "false"),
            ];
            if req.bus_only {
                params.push(("mode", "bus"));
            }
            let path = format!("Journey/JourneyResults/{from}/to/{to}");
            let data: Value = self.fetch(&path, &params).await?;
            if data.get("toLocationDisambiguation").is_some()
                || data.get("fromLocationDisambiguation").is_some()
            {
                return Some(JourneyResult {
                    trip_patterns: vec![],
                });
            }
            let mut result = parse(&data, req.include_geometry)?;
            if req.bus_only {
                result.trip_patterns.retain(bus_trip);
            }
            result.prioritise();
            // For complex public stop-to-stop trips, try one targeted query
            // within the existing rate budget. A GPS fix or street address
            // must only be submitted once. Keep the primary answer on failure.
            if matches!(&req.from,JourneyOrigin::Stop(id) if id.starts_with(STOP))
                && req.to.starts_with(STOP)
                && result
                    .trip_patterns
                    .first()
                    .is_some_and(|t| t.changes() >= 2)
            {
                params.push(("journeyPreference", "leastinterchange"));
                let extra = tokio::time::timeout(
                    std::time::Duration::from_secs(2),
                    self.fetch::<Value>(&path, &params),
                )
                .await
                .ok()
                .flatten();
                if let Some(more) = extra.and_then(|v| parse(&v, req.include_geometry)) {
                    add_simpler(&mut result, more, req.bus_only);
                }
            }
            Some(result)
        };
        // GPS origins and the walk from them must never enter the shared cache.
        let mut copy = match &req.from {
            JourneyOrigin::Position(_) => query.await,
            JourneyOrigin::Stop(_) => {
                let key = (
                    from.clone(),
                    to.clone(),
                    format!("{date}{clock}"),
                    req.include_geometry,
                    req.bus_only,
                );
                self.journeys.get(key, query).await.map(|r| (*r).clone())
            }
        }
        .ok_or(StatusCode::BAD_GATEWAY)?;
        copy.trip_patterns
            .truncate(req.num_results.unwrap_or(5).clamp(1, 8) as usize);
        Ok(copy)
    }
}

fn add_simpler(result: &mut JourneyResult, mut more: JourneyResult, bus_only: bool) {
    let Some(current) = result.trip_patterns.first() else {
        return;
    };
    let changes = current.changes();
    more.prioritise();
    if let Some(trip) = more.trip_patterns.into_iter().find(|t| {
        t.changes() < changes
            && TripPattern::rides(&t.legs) > 0
            && (!bus_only || bus_trip(t))
            && !t.legs.iter().any(|l| l.cancelled)
            && !result.trip_patterns.iter().any(|existing| {
                existing.start_time == t.start_time
                    && existing.end_time == t.end_time
                    && existing.changes() == t.changes()
                    && !existing.legs.iter().any(|l| l.cancelled)
            })
    }) {
        result.trip_patterns.push(trip);
        result.prioritise();
    }
}

fn bus_trip(trip: &TripPattern) -> bool {
    trip.legs.iter().any(|l| l.mode == TransportMode::Bus)
        && trip
            .legs
            .iter()
            .all(|l| matches!(l.mode, TransportMode::Bus | TransportMode::Foot))
}

fn parse(data: &Value, geometry: bool) -> Option<JourneyResult> {
    let journeys = data.get("journeys")?.as_array()?;
    let trip_patterns = journeys
        .iter()
        .filter_map(|j| {
            let legs = j["legs"]
                .as_array()?
                .iter()
                .map(|l| leg(l, geometry))
                .collect::<Option<Vec<_>>>()?;
            if legs.is_empty() {
                return None;
            }
            Some(TripPattern {
                start_time: time(j["startDateTime"].as_str()?)?,
                end_time: time(j["arrivalDateTime"].as_str()?)?,
                duration: j["duration"].as_i64()?.checked_mul(60)?,
                legs,
            })
        })
        .collect::<Vec<_>>();
    if !journeys.is_empty() && trip_patterns.is_empty() {
        return None;
    }
    Some(JourneyResult { trip_patterns })
}
fn mode(s: &str) -> TransportMode {
    match s {
        "walking" | "walk" => TransportMode::Foot,
        "tube" | "dlr" => TransportMode::Metro,
        "bus" | "bus-replacement" | "public-bus" => TransportMode::Bus,
        "coach" => TransportMode::Coach,
        "rail" | "train" | "overground" | "national-rail" | "elizabeth-line" => TransportMode::Rail,
        "tram" => TransportMode::Tram,
        "river" | "river-bus" | "river-tour" => TransportMode::Water,
        _ => TransportMode::Unknown,
    }
}

fn point_id(p: &Value) -> Option<String> {
    let individual = p["individualStopId"].as_str();
    // Match the bus bay in Route/Sequence, but use the station for rail.
    let id = individual
        .filter(|s| s.starts_with("4900"))
        .or_else(|| p["naptanId"].as_str())
        .or(individual)?;
    valid(id).then(|| format!("{STOP}{id}"))
}
fn point_name(p: &Value) -> String {
    let name = p["commonName"].as_str().unwrap_or("Stopp");
    if let Some(letter) = p["stopLetter"]
        .as_str()
        .filter(|s| !s.is_empty() && !s.starts_with("->"))
    {
        return format!("{name} · {letter}");
    }
    name.to_string()
}
fn notices(leg: &Value) -> Vec<Notice> {
    let mut list = Vec::new();
    for info in ["disruptions", "plannedWorks"]
        .into_iter()
        .filter_map(|k| leg[k].as_array())
        .flatten()
    {
        if let Some(s) = ["description", "summary", "details"]
            .into_iter()
            .filter_map(|k| info[k].as_str())
            .map(str::trim)
            .find(|s| !s.is_empty())
            && !list.iter().any(|n: &Notice| n.text == s)
        {
            list.push(Notice {
                text: if info["category"] == "PlannedWork" {
                    format!("Planlagt arbeid · {s}")
                } else {
                    s.to_owned()
                },
                published: info["lastUpdate"].as_str().and_then(time),
            });
        }
    }
    if list.is_empty() && leg["isDisrupted"] == true {
        list.push(Notice {
            text: "TfL melder avvik på denne strekninga.".into(),
            published: None,
        });
    }
    list
}

fn leg(l: &Value, geometry: bool) -> Option<Leg> {
    let from = &l["departurePoint"];
    let to = &l["arrivalPoint"];
    let option = &l["routeOptions"][0];
    let transport = mode(l["mode"]["id"].as_str()?);
    let walk = transport == TransportMode::Foot;
    let destination = option["directions"][0]
        .as_str()
        .filter(|s| !s.is_empty())
        .map(str::to_owned);
    let line = option["name"]
        .as_str()
        .filter(|s| !walk && !s.is_empty())
        .map(|name| {
            let id = option["lineIdentifier"]["id"]
                .as_str()
                .filter(|s| valid(s))
                .map(|s| format!("{LINE}{s}"))
                .unwrap_or_default();
            LineSummary {
                id,
                name: name.into(),
                public_code: name.into(),
            }
        });
    let expected_start = time(l["departureTime"].as_str()?)?;
    let aimed_start = l["scheduledDepartureTime"].as_str().and_then(time);
    let realtime = aimed_start.as_ref().is_some_and(|s| *s != expected_start);
    let mut intermediate_stops = Vec::new();
    if !walk && let Some(points) = l["path"]["stopPoints"].as_array() {
        // The destination is included. TfL doesn't give stop times or
        // coordinates here. Never interpolate them from a route line.
        for p in points.iter().take(points.len().saturating_sub(1)) {
            let Some(name) = p["name"].as_str() else {
                continue;
            };
            intermediate_stops.push(IntermediateStop {
                stop_id: p["id"]
                    .as_str()
                    .filter(|s| valid(s))
                    .map(|s| format!("{STOP}{s}")),
                name: name.into(),
                index: None,
                cancelled: false,
                realtime: None,
                position: None,
                expected_arrival: None,
                aimed_arrival: None,
                expected_departure: None,
                aimed_departure: None,
            });
        }
    }
    let polyline = if geometry {
        l["path"]["lineString"]
            .as_str()
            .and_then(|s| serde_json::from_str::<Vec<[f64; 2]>>(s).ok())
            .and_then(|list| encode(list.into_iter().map(|[lat, lon]| [lon, lat])))
    } else {
        None
    };
    Some(Leg {
        from_id: point_id(from),
        to_id: point_id(to),
        from_name: point_name(from),
        to_name: point_name(to),
        from_lat: from["lat"].as_f64()?,
        from_lon: from["lon"].as_f64()?,
        to_lat: to["lat"].as_f64()?,
        to_lon: to["lon"].as_f64()?,
        mode: transport,
        expected_start,
        expected_end: time(l["arrivalTime"].as_str()?)?,
        aimed_start,
        aimed_end: l["scheduledArrivalTime"].as_str().and_then(time),
        service_journey_id: None,
        service_date: None,
        line,
        destination,
        boarding: (!walk).then_some(Boarding {
            index: 0,
            expected_arrival: None,
            realtime,
            approach: None,
        }),
        cancelled: false,
        polyline,
        intermediate_stops,
        notices: notices(l),
        roads: vec![],
    })
}

/// Shared five-decimal polyline format, accepting GeoJSON [longitude, latitude].
pub(super) fn encode(points: impl Iterator<Item = [f64; 2]>) -> Option<String> {
    let mut previous = [0i32; 2];
    let mut out = String::new();
    let mut count = 0;
    for [lon, lat] in points {
        if lon.abs() > 180. || lat.abs() > 85. || count >= 12000 {
            return None;
        }
        for (v, prev) in [lat, lon].iter().zip(&mut previous) {
            let scaled = (v * 100000.).round() as i32;
            let delta = scaled - *prev;
            *prev = scaled;
            let mut u = ((delta << 1) ^ (delta >> 31)) as u32;
            while u >= 32 {
                out.push(((u & 31) as u8 + 95) as char);
                u >>= 5
            }
            out.push((u as u8 + 63) as char);
        }
        count += 1;
    }
    (count >= 2).then_some(out)
}
#[cfg(test)]
mod tests {
    use super::*;
    fn journey(modes: &[&str], end: u32) -> TripPattern {
        let leg = |mode: &str| {
            serde_json::json!({"mode":mode,"from_name":"A","to_name":"B",
        "from_lat":51.5,"from_lon":0.0,"to_lat":51.5,"to_lon":0.1,"expected_start":"12:00","expected_end":"12:01"})
        };
        serde_json::from_value(serde_json::json!({
            "start_time":"2026-12-31T12:00:00Z", "end_time":format!("2026-12-31T12:{end:02}:00Z"),
            "duration":end*60, "legs":modes.iter().copied().map(leg).collect::<Vec<_>>()
        }))
        .unwrap()
    }
    #[test]
    fn bus_filter_allows_walking_links_but_requires_a_bus() {
        assert!(bus_trip(&journey(&["foot", "bus", "foot"], 2)));
        assert!(!bus_trip(&journey(&["foot"], 2)));
        assert!(!bus_trip(&journey(&["bus", "metro"], 2)));
    }
    #[test]
    fn supplement_respects_bus_mode_and_keeps_the_faster_option() {
        let mut primary = JourneyResult {
            trip_patterns: vec![journey(&["bus", "bus", "bus"], 30)],
        };
        let mut cancelled = journey(&["bus"], 12);
        cancelled.legs[0].cancelled = true;
        let extra = JourneyResult {
            trip_patterns: vec![
                journey(&["metro"], 10),
                journey(&["foot"], 11),
                cancelled,
                journey(&["bus", "bus"], 35),
                journey(&["foot", "bus"], 40),
            ],
        };
        add_simpler(&mut primary, extra, true);
        assert_eq!(primary.trip_patterns.len(), 2);
        assert_eq!(primary.fewer_changes(), Some((2, 600)));
        assert!(primary.trip_patterns.iter().all(bus_trip));
    }
    #[test]
    fn a_slower_direct_alternative_is_not_listed_twice() {
        let direct = journey(&["bus"], 55);
        let mut primary = JourneyResult {
            trip_patterns: vec![journey(&["bus", "bus", "bus"], 30), direct.clone()],
        };
        add_simpler(
            &mut primary,
            JourneyResult {
                trip_patterns: vec![direct],
            },
            true,
        );
        assert_eq!(primary.trip_patterns.len(), 2);
        assert_eq!(primary.trip_patterns[0].changes(), 2);
    }
    #[test]
    fn tube_without_intermediate_times_keeps_names_and_disruptions() {
        let point = serde_json::json!({"naptanId":"940GZZLUOXC","commonName":"Oxford Circus","lat":51.5,"lon":-0.1});
        let raw = serde_json::json!({"departurePoint":point,"arrivalPoint":point,"departureTime":"2026-07-02T09:00:00",
            "arrivalTime":"2026-07-02T09:06:00","mode":{"id":"tube"},"routeOptions":[{"name":"Victoria","lineIdentifier":{"id":"victoria"}}],
            "path":{"stopPoints":[{"name":"Euston","id":"940GZZLUEUS"},{"name":"Oxford Circus"}],"lineString":"[[51.50,-0.1],[51.51,-0.2]]"},
            "disruptions":[{"description":"Delay"}]});
        let l = leg(&raw, true).unwrap();
        assert_eq!(l.mode, TransportMode::Metro);
        assert_eq!(l.intermediate_stops.len(), 1);
        assert!(l.intermediate_stops[0].expected_arrival.is_none());
        assert!(l.expected_start.ends_with("+01:00"));
        assert_eq!(l.notices[0].text, "Delay");
        assert!(leg(&raw, false).unwrap().polyline.is_none());
        assert_eq!(
            crate::traffic::geometry::decode(l.polyline.as_deref().unwrap()).unwrap(),
            [[-0.1, 51.5], [-0.2, 51.51]]
        );
    }
}

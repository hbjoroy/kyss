use super::*;
use kyss_shared::{
    Boarding, IntermediateStop, JourneyOrigin, JourneyRequest, JourneyResult, Leg, LineSummary,
    Notice, TransportMode, TripPattern,
};
use stops::Stations;

fn coordinates(stations: &Stations, id: &str) -> Result<Position, StatusCode> {
    let place = &stations
        .get(key(id, STOP)?)
        .ok_or(StatusCode::BAD_REQUEST)?
        .stop;
    Ok(Position {
        latitude: place.lat,
        longitude: place.lon,
    })
}
fn format_point(p: Position) -> String {
    format!("{:.5},{:.5}", p.latitude, p.longitude)
}

struct Endpoint {
    id: Option<String>,
    name: String,
    lat: f64,
    lon: f64,
}
fn endpoint(v: &Value, stations: &Stations, fallback: &str) -> Option<Endpoint> {
    let lat = v["lat"].as_f64()?;
    let lon = v["lon"].as_f64()?;
    if !athens::in_area(Position {
        latitude: lat,
        longitude: lon,
    }) {
        return None;
    }
    let stop = stations.get(text(v, "stop")).map(|s| &s.stop);
    Some(Endpoint {
        id: stop.map(|s| s.id.clone()),
        name: stop.map_or_else(|| fallback.to_owned(), |s| s.name.clone()),
        lat,
        lon,
    })
}
fn leg(v: &Value, stations: &Stations, from: &str, to: &str, geo: bool, bus: bool) -> Option<Leg> {
    let a = endpoint(&v["from"], stations, from)?;
    let b = endpoint(&v["to"], stations, to)?;
    let mode = match (text(v, "kind"), text(v, "mode")) {
        ("walk", _) => TransportMode::Foot,
        ("ride", "bus" | "trolley") => TransportMode::Bus,
        ("ride", "metro") if !bus => TransportMode::Metro,
        ("ride", "tram") if !bus => TransportMode::Tram,
        _ => return None,
    };
    let id = text(v, "line");
    let transit = mode != TransportMode::Foot;
    if transit && (!valid(id) || a.id.is_none() || b.id.is_none()) {
        return None;
    }
    let start = v["depart_at"].as_i64()?;
    let end = v["arrive_at"].as_i64()?;
    if end < start {
        return None;
    }
    let line = transit.then(|| LineSummary {
        id: format!("{LINE}{id}"),
        public_code: code(id),
        name: code(id),
    });
    let head = text(v, "headsign");
    let run = text(v, "run");
    Some(Leg {
        from_id: a.id,
        to_id: b.id,
        from_name: a.name,
        to_name: b.name,
        from_lat: a.lat,
        from_lon: a.lon,
        to_lat: b.lat,
        to_lon: b.lon,
        expected_start: time(start)?,
        expected_end: time(end)?,
        aimed_start: None,
        aimed_end: None,
        polyline: if geo { shape(&v["shape"]) } else { None },
        line,
        destination: (!head.is_empty()).then(|| stops::heading(head)),
        service_journey_id: (transit && valid(run) && run.contains(":run:"))
            .then(|| format!("{RUN}{run}")),
        service_date: None,
        boarding: transit.then(|| Boarding {
            index: 0,
            expected_arrival: None,
            realtime: mode == TransportMode::Bus && text(v, "source") == "live",
            approach: None,
        }),
        notices: vec![],
        mode,
        cancelled: false,
        intermediate_stops: vec![],
        roads: vec![],
    })
}

fn parse(data: &Value, stations: &Stations, req: &JourneyRequest) -> Option<JourneyResult> {
    let from = match &req.from {
        JourneyOrigin::Position(_) => "Her eg er",
        JourneyOrigin::Stop(id) => &stations.get(id.strip_prefix(STOP)?)?.stop.name,
    };
    let to = &stations.get(req.to.strip_prefix(STOP)?)?.stop.name;
    let raw = data["itineraries"].as_array()?;
    let trips = raw
        .iter()
        .filter_map(|item| {
            let legs = item["legs"]
                .as_array()?
                .iter()
                .map(|v| leg(v, stations, from, to, req.include_geometry, req.bus_only))
                .collect::<Option<Vec<_>>>()?;
            if TripPattern::rides(&legs) == 0 {
                return None;
            }
            let start = item["depart_at"].as_i64()?;
            let end = item["arrive_at"].as_i64()?;
            if end <= start {
                return None;
            }
            Some(TripPattern {
                start_time: time(start)?,
                end_time: time(end)?,
                duration: end - start,
                legs,
            })
        })
        .collect::<Vec<_>>();
    if trips.is_empty() && !raw.is_empty() {
        return None;
    }
    Some(JourneyResult {
        trip_patterns: trips,
    })
}

fn enrich(leg: &mut Leg, run: &Value, stations: &Stations) {
    let Some(line) = leg.line.as_ref() else {
        return;
    };
    if line.id.strip_prefix(LINE) != run["line"].as_str() {
        return;
    }
    let Some(calls) = run["stops"].as_array() else {
        return;
    };
    let index =
        |id: Option<&str>, slice: &[Value]| slice.iter().position(|v| v["stop"].as_str() == id);
    let Some(i) = index(
        leg.from_id.as_deref().and_then(|s| s.strip_prefix(STOP)),
        calls,
    ) else {
        return;
    };
    let Some(n) = index(
        leg.to_id.as_deref().and_then(|s| s.strip_prefix(STOP)),
        &calls[i + 1..],
    ) else {
        return;
    };
    if run["status"] == "cancelled" {
        leg.cancelled = true;
    }
    if let Some(b) = &mut leg.boarding {
        b.index = i;
        if b.realtime {
            leg.aimed_start = calls[i]["scheduled_at"].as_i64().and_then(time);
        }
    }
    leg.intermediate_stops = calls[i + 1..i + 1 + n]
        .iter()
        .enumerate()
        .filter_map(|(offset, c)| {
            let s = &stations.get(text(c, "stop"))?.stop;
            let expected = c["at"].as_i64().and_then(time);
            let aimed = c["scheduled_at"].as_i64().and_then(time);
            Some(IntermediateStop {
                stop_id: Some(s.id.clone()),
                name: s.name.clone(),
                position: Some([s.lon, s.lat]),
                index: Some(i + offset + 1),
                cancelled: false,
                realtime: Some(c["source"] == "live" && leg.mode == TransportMode::Bus),
                expected_arrival: expected.clone(),
                expected_departure: expected,
                aimed_arrival: aimed.clone(),
                aimed_departure: aimed,
            })
        })
        .collect();
}

async fn details(app: &Arc<Athens>, result: &mut JourneyResult, stations: &Stations) {
    // Bound secondary requests independently. Missing details never prevent
    // showing a plan and no extra request carries the traveller's location.
    let mut jobs = tokio::task::JoinSet::new();
    let mut ids = Vec::new();
    for id in result
        .trip_patterns
        .iter()
        .flat_map(|t| &t.legs)
        .filter_map(|l| l.service_journey_id.as_deref())
        .filter_map(|id| id.strip_prefix(RUN))
    {
        if !ids.contains(&id) {
            ids.push(id);
        }
        if ids.len() == 4 {
            break;
        }
    }
    for id in ids.into_iter().map(str::to_owned) {
        let a = app.clone();
        jobs.spawn(async move {
            let run = a.run(&id).await;
            (id, run)
        });
    }
    let alerts = app.alerts.get((), app.get("alerts", &[], 500000));
    let work = async {
        while let Some(job) = jobs.join_next().await {
            if let Ok((id, Some(data))) = job
                && data["run"]["id"] == id
            {
                for leg in result.trip_patterns.iter_mut().flat_map(|t| &mut t.legs) {
                    if leg
                        .service_journey_id
                        .as_deref()
                        .and_then(|s| s.strip_prefix(RUN))
                        == Some(&id)
                    {
                        enrich(leg, &data["run"], stations)
                    }
                }
            }
        }
    };
    let (alerts, _) = tokio::join!(alerts, work);
    if let Some(info) = alerts
        && let Some(alerts) = info["alerts"].as_array()
    {
        for leg in result.trip_patterns.iter_mut().flat_map(|p| &mut p.legs) {
            let Some(id) = leg.line.as_ref().and_then(|l| l.id.strip_prefix(LINE)) else {
                continue;
            };
            for a in alerts
                .iter()
                .filter(|a| {
                    a["lines"]
                        .as_array()
                        .is_some_and(|v| v.iter().any(|l| l == id))
                })
                .take(2)
            {
                if let Some(title) = a["title"].as_str().filter(|s| !s.is_empty()) {
                    leg.notices.push(Notice {
                        text: title.chars().take(260).collect(),
                        published: None,
                    })
                }
            }
        }
    }
}

pub(super) async fn plan(
    State(app): State<Arc<Athens>>,
    Json(req): Json<JourneyRequest>,
) -> Result<Json<JourneyResult>, StatusCode> {
    key(&req.to, STOP)?;
    let start = match &req.date_time {
        Some(s) => DateTime::parse_from_rfc3339(s)
            .map_err(|_| StatusCode::BAD_REQUEST)?
            .timestamp(),
        None => Utc::now().timestamp(),
    };
    match &req.from {
        JourneyOrigin::Stop(id) if id != &req.to => {
            key(id, STOP)?;
        }
        JourneyOrigin::Position(p) if athens::in_area(*p) => {}
        _ => return Err(StatusCode::BAD_REQUEST),
    }
    let stations = app.stations().await?;
    let from = match &req.from {
        JourneyOrigin::Position(p) => *p,
        JourneyOrigin::Stop(id) => coordinates(&stations, id)?,
    };
    let to = coordinates(&stations, &req.to)?;
    let mode = if req.bus_only {
        "bus"
    } else {
        "bus,metro,tram"
    };
    let data: Value = {
        let _permit = app
            .planner
            .acquire()
            .await
            .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?;
        app.get(
            "plan",
            &[
                ("from", &format_point(from)),
                ("to", &format_point(to)),
                ("after", &start.to_string()),
                ("modes", mode),
                ("n", "5"),
            ],
            2500000,
        )
        .await
        .ok_or(StatusCode::BAD_GATEWAY)?
    };
    let mut result = parse(&data, &stations, &req).ok_or(StatusCode::BAD_GATEWAY)?;
    result.prioritise();
    result
        .trip_patterns
        .truncate(req.num_results.unwrap_or(5).clamp(1, 5) as usize);
    if req.include_traffic && !result.trip_patterns.is_empty() {
        let _ = tokio::time::timeout(
            Duration::from_millis(2800),
            details(&app, &mut result, &stations),
        )
        .await;
        result.prioritise();
    }
    Ok(Json(result))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[tokio::test]
    async fn wrong_area_and_mixed_stops_are_rejected_before_fetching() {
        let app = Arc::new(Athens::new());
        for from in [
            json!({"latitude":51.48,"longitude":-0.19}),
            json!("NSR:StopPlace:1"),
            json!("ATH:Stop:oasa:../other"),
            json!("ATH:Stop:oasa:100"),
        ] {
            let request = serde_json::from_value(json!({
                "from":from, "to":"ATH:Stop:oasa:100"
            }))
            .unwrap();
            assert_eq!(
                plan(State(app.clone()), Json(request)).await.unwrap_err(),
                StatusCode::BAD_REQUEST
            );
        }
    }
    #[test]
    fn supported_modes_keep_their_own_realtime_semantics() {
        let mut places = Stations::new();
        for stop in ["oasa:1", "oasa:2"] {
            let (id, station) = stops::fixture(stop);
            places.insert(id, station);
        }
        let mut v = json!({
            "from":{"stop":"oasa:1","lat":37.98,"lon":23.73},
            "to":{"stop":"oasa:2","lat":37.981,"lon":23.74},
            "depart_at":1798737300, "arrive_at":1798738600,
            "line":"oasa:Χ95", "kind":"ride","mode":"bus","source":"live",
            "shape":[[37.98,23.73],[37.981,23.74]]
        });
        let bus = leg(&v, &places, "", "", true, true).unwrap();
        assert_eq!(bus.line.unwrap().public_code, "X95");
        assert!(bus.boarding.unwrap().realtime);
        assert_eq!(
            crate::traffic::geometry::decode(&bus.polyline.unwrap()).unwrap()[0],
            [23.73, 37.98]
        );
        for mode in ["metro", "tram"] {
            v["mode"] = json!(mode);
            assert!(leg(&v, &places, "", "", false, true).is_none());
            let rail = leg(&v, &places, "", "", false, false).unwrap();
            assert!(!rail.boarding.unwrap().realtime);
            assert!(rail.polyline.is_none());
        }
    }
}

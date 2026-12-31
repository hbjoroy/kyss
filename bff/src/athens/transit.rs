use super::*;
use kyss_shared::{
    london::{Arrival, Route},
    transit::Place,
};
use serde_json::json;

fn label(v: &Value) -> String {
    stops::name(text(v, "name"), v["name_en"].as_str())
}
fn status(v: &Value) -> String {
    if v["source"] == "live" {
        "Sanntid".into()
    } else {
        "Rutetid".into()
    }
}
pub(super) async fn board(
    State(a): State<Arc<Athens>>,
    Query(q): Query<Id>,
) -> Result<Json<Board>, StatusCode> {
    let id = key(&q.id, STOP)?;
    let data = a
        .read(&format!("stops/{}", encode(id)))
        .await
        .ok_or(StatusCode::BAD_GATEWAY)?;
    if data["stop"]["id"] != id {
        return Err(StatusCode::BAD_GATEWAY);
    }
    let name = label(&data["stop"]);
    let now = Utc::now().timestamp();
    let mut arrivals = data["arrivals"]
        .as_array()
        .ok_or(StatusCode::BAD_GATEWAY)?
        .iter()
        .filter_map(|v| {
            let at = v["at"].as_i64()?;
            let line = text(v, "line");
            if !(now - 20..=now + 7200).contains(&at) || !valid(line) {
                return None;
            }
            let run = text(v, "run");
            Some(Arrival {
                stop: q.id.clone(),
                name: name.clone(),
                line: format!("{LINE}{line}"),
                code: code(line),
                towards: stops::heading(text(v, "headsign")),
                platform: text(v, "platform").into(),
                expected: time(at)?,
                location: status(v),
                vehicle: (valid(run) && run.contains(":run:")).then(|| format!("{RUN}{run}")),
            })
        })
        .collect::<Vec<_>>();
    arrivals.sort_by_cached_key(|r| DateTime::parse_from_rfc3339(&r.expected).ok());
    Ok(Json(Board {
        name,
        arrivals,
        partial: false,
        estimate: None,
    }))
}

pub(super) async fn line(
    State(a): State<Arc<Athens>>,
    Query(q): Query<Id>,
) -> Result<Json<LondonLine>, StatusCode> {
    let id = key(&q.id, LINE)?;
    let data = a
        .read(&format!("lines/{}", encode(id)))
        .await
        .ok_or(StatusCode::BAD_GATEWAY)?;
    if data["line"]["id"] != id {
        return Err(StatusCode::BAD_GATEWAY);
    }
    let routes = data["patterns"]
        .as_array()
        .ok_or(StatusCode::BAD_GATEWAY)?
        .iter()
        .take(28)
        .filter_map(|v| {
            let stops = v["stops"]
                .as_array()?
                .iter()
                .filter_map(|id| {
                    let key = id.as_str().filter(|s| valid(s))?;
                    let s = &data["stops"][key];
                    let point = [s["lon"].as_f64()?, s["lat"].as_f64()?];
                    Some(Place {
                        id: format!("{STOP}{key}"),
                        name: label(s),
                        point,
                    })
                })
                .collect::<Vec<_>>();
            if stops.len() < 2 {
                return None;
            }
            Some(Route {
                name: format!(
                    "{} → {} ({} stopp)",
                    stops.first()?.name,
                    stops.last()?.name,
                    stops.len()
                ),
                stops,
                path: shape(&v["shape"]),
            })
        })
        .collect::<Vec<_>>();
    if routes.is_empty() {
        return Err(StatusCode::BAD_GATEWAY);
    }
    Ok(Json(LondonLine {
        code: code(id),
        routes,
    }))
}
pub(super) async fn run(
    State(a): State<Arc<Athens>>,
    Query(q): Query<Id>,
) -> Result<Json<Board>, StatusCode> {
    let id = key(&q.id, RUN)?;
    let data = a.run(id).await.ok_or(StatusCode::BAD_GATEWAY)?;
    let run = &data["run"];
    let line = text(run, "line");
    if run["id"] != id || !valid(line) {
        return Err(StatusCode::BAD_GATEWAY);
    }
    let stations = a.stations().await?;
    let name = stops::heading(text(run, "headsign"));
    let arrivals = run["stops"]
        .as_array()
        .ok_or(StatusCode::BAD_GATEWAY)?
        .iter()
        .filter_map(|c| {
            let place = &stations.get(text(c, "stop"))?.stop;
            let at = c["at"].as_i64()?;
            Some(Arrival {
                stop: place.id.clone(),
                name: place.name.clone(),
                line: format!("{LINE}{line}"),
                code: code(line),
                towards: name.clone(),
                platform: text(c, "platform").into(),
                expected: time(at)?,
                location: if c["passed"] == true && c["source"] == "live" {
                    "Passert".into()
                } else {
                    status(c)
                },
                vehicle: None,
            })
        })
        .collect();
    Ok(Json(Board {
        name,
        arrivals,
        partial: false,
        estimate: None,
    }))
}

#[derive(Deserialize)]
pub(super) struct Vehicle {
    id: String,
    line: String,
}
fn position(v: &Value, id: &str, line: &str, now: i64) -> Option<Value> {
    // A different bus on the same line is not the user's ride.
    if v["run"] != id || v["line"] != line {
        return None;
    }
    let p = &v["position"];
    let estimate = match (text(p, "kind"), text(v, "mode")) {
        ("gps", "bus" | "trolley") => false,
        ("estimate", "tram" | "metro") => true,
        _ => return None,
    };
    let updated = p["at"].as_i64()?;
    let expires = updated + if estimate { 45 } else { 120 };
    let point = Position {
        latitude: p["lat"].as_f64()?,
        longitude: p["lon"].as_f64()?,
    };
    if now >= expires || updated > now + 15 || !athens::in_area(point) {
        return None;
    }
    Some(
        json!({"id":format!("{RUN}{id}"),"latitude":point.latitude,"longitude":point.longitude,
        "estimated":estimate,"updated_ms":updated*1000,"valid_until_ms":expires*1000}),
    )
}
// While GTFS is expired the daily schedule adds @HHMM to the trip ID.
// A GPS entry can use the same trip ID without the daily suffix. Treat it
// as a candidate only, then verify the entire stop sequence and schedule.
fn gps_candidate(id: &str) -> Option<String> {
    let (trip, date) = id.strip_prefix("oasa:run:")?.rsplit_once(':')?;
    let (base, start) = trip.split_once('@')?;
    if start.len() != 4
        || !start.bytes().all(|c| c.is_ascii_digit())
        || base.rsplit_once('_')?.1 != start
    {
        return None;
    }
    Some(format!("oasa:run:{base}:{date}"))
}

fn same_service(a: &Value, b: &Value, line: &str) -> bool {
    if a["line"] != line
        || b["line"] != line
        || text(a, "pattern").is_empty()
        || a["pattern"] != b["pattern"]
        || a["status"] == "cancelled"
        || b["status"] != "running"
    {
        return false;
    }
    let (Some(x), Some(y)) = (a["stops"].as_array(), b["stops"].as_array()) else {
        return false;
    };
    x.len() >= 2
        && x.len() == y.len()
        && x.iter().zip(y).all(|(s, t)| {
            !text(s, "stop").is_empty()
                && s["stop"] == t["stop"]
                && s["scheduled_at"].is_i64()
                && s["scheduled_at"] == t["scheduled_at"]
        })
}

async fn locate(a: &Athens, id: &str, line: &str) -> Option<Value> {
    let data = a.read(&format!("lines/{}/vehicles", encode(line))).await?;
    let vehicles = data["vehicles"].as_array()?;
    let find = |run: &str| {
        vehicles
            .iter()
            .find_map(|v| position(v, run, line, Utc::now().timestamp()))
    };
    if let Some(exact) = find(id) {
        return Some(exact);
    }
    let alternate = gps_candidate(id)?;
    let mut report = find(&alternate)?;
    let (scheduled, live) = tokio::join!(a.run(id), a.run(&alternate));
    let (scheduled, live) = (scheduled?, live?);
    if scheduled["run"]["id"] != id
        || live["run"]["id"] != alternate
        || !same_service(&scheduled["run"], &live["run"], line)
    {
        return None;
    }
    report["live_id"] = report["id"].take();
    report["id"] = json!(format!("{RUN}{id}"));
    Some(report)
}

pub(super) async fn positions(
    State(a): State<Arc<Athens>>,
    Json(req): Json<Vec<Vehicle>>,
) -> Result<Json<Vec<Value>>, StatusCode> {
    if req.is_empty() || req.len() > 2 {
        return Err(StatusCode::BAD_REQUEST);
    }
    let mut results = Vec::new();
    for v in req {
        let id = key(&v.id, RUN)?;
        let line = key(&v.line, LINE)?;
        if let Some(v) = locate(&a, id, line).await {
            results.push(v)
        }
    }
    Ok(Json(results))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn daily_schedule_alias_never_matches_another_trip() {
        let daily = "oasa:run:1025_day_4_2179_1915@1915:2026-12-31";
        assert_eq!(
            gps_candidate(daily).as_deref(),
            Some("oasa:run:1025_day_4_2179_1915:2026-12-31")
        );
        assert!(gps_candidate(&daily.replace("@1915", "@1920")).is_none());
        assert!(gps_candidate(&daily.replace("oasa", "stasy")).is_none());
        let mut live = json!({"line":"X95", "pattern":"p", "status":"running", "stops":[
            {"stop":"s", "scheduled_at":10},{"stop":"d", "scheduled_at":50}]});
        let scheduled = live.clone();
        assert!(same_service(&scheduled, &live, "X95"));
        live["stops"][1]["scheduled_at"] = json!(80);
        assert!(!same_service(&scheduled, &live, "X95"));
        live["stops"][1] = json!({"stop":"other", "scheduled_at":50});
        assert!(!same_service(&scheduled, &live, "X95"));
    }
    #[test]
    fn match_a_run_and_expire_estimates_and_gps_separately() {
        let mut v = json!({"run":"a","line":"X95","mode":"bus","position":{"lat":37.98,"lon":23.73,"kind":"gps","at":200}});
        assert_eq!(position(&v, "a", "X95", 270).unwrap()["estimated"], false);
        assert!(position(&v, "b", "X95", 205).is_none());
        assert!(position(&v, "a", "X96", 205).is_none());
        assert!(position(&v, "a", "X95", 320).is_none());
        v["mode"] = json!("metro");
        assert!(position(&v, "a", "X95", 210).is_none());
        v["position"]["kind"] = json!("estimate");
        assert_eq!(position(&v, "a", "X95", 210).unwrap()["estimated"], true);
        assert!(position(&v, "a", "X95", 245).is_none());
    }
}

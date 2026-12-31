//! A separate, demand-driven provider. Never guess which country to search by
//! sending the same query to both providers.
mod address;
mod arrivals;
mod estimate;
mod journey;
mod line;
mod places;
mod walk;

use crate::traffic::{Cache, read_bounded};
use axum::{
    Extension, Json, Router,
    extract::Query,
    http::StatusCode,
    routing::{get, post},
};
use chrono::{DateTime, NaiveDateTime, TimeZone, Utc};
use chrono_tz::Europe::London as UK;
use kyss_shared::{
    JourneyResult, Stop,
    london::{Board, LondonLine, STOP},
};
use serde::{Deserialize, de::DeserializeOwned};
use std::{
    collections::VecDeque,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};
use tokio::sync::Semaphore;

pub struct London {
    http: reqwest::Client,
    key: Option<String>,
    budget: Mutex<VecDeque<Instant>>,
    concurrent: Semaphore,
    searches: Cache<String, Vec<Stop>>,
    journeys: Cache<journey::Key, JourneyResult>,
    places: Cache<String, arrivals::Station>,
    arrivals: Cache<String, Vec<arrivals::Prediction>>,
    lines: Cache<String, LondonLine>,
}

impl London {
    pub fn new() -> Self {
        Self {
            http: reqwest::Client::new(),
            key: std::env::var("TFL_APP_KEY").ok().filter(|s| !s.is_empty()),
            budget: Mutex::new(VecDeque::new()),
            concurrent: Semaphore::new(10),
            searches: Cache::new(3600, 150, 4),
            journeys: Cache::new(23, 40, 5),
            places: Cache::new(3600, 64, 3),
            arrivals: Cache::new(15, 60, 8),
            lines: Cache::new(1800, 18, 3),
        }
    }

    async fn fetch<T: DeserializeOwned>(
        &self,
        path: &str,
        parameters: &[(&str, &str)],
    ) -> Option<T> {
        let _permit = self.concurrent.try_acquire().ok()?;
        {
            let mut recent = self.budget.lock().ok()?;
            while recent
                .front()
                .is_some_and(|t| t.elapsed() >= Duration::from_secs(60))
            {
                recent.pop_front();
            }
            if recent.len() >= if self.key.is_some() { 420 } else { 45 } {
                return None;
            }
            recent.push_back(Instant::now());
        }
        let mut req = self
            .http
            .get(format!("https://api.tfl.gov.uk/{path}"))
            .header("User-Agent", "Kyss/0.2 (kyss.bjoroy.me)")
            .timeout(Duration::from_secs(6))
            .query(parameters);
        if let Some(key) = &self.key {
            req = req.query(&[("app_key", key)])
        }
        read_bounded(req, 3_000_000).await
    }

    pub async fn search(&self, q: &str) -> Result<Vec<Stop>, StatusCode> {
        let query = q.trim().replace('’', "'");
        let q = query.as_str();
        if q.chars().count() < 2 || q.len() > 100 {
            return Err(StatusCode::BAD_REQUEST);
        }
        if let Some(place) = address::suggest(q) {
            return Ok(vec![place]);
        }
        self.searches
            .get(q.to_lowercase(), async {
                let data: Matches = self
                    .fetch("StopPoint/Search", &[("query", q), ("maxResults", "30")])
                    .await?;
                Some(search_results(data, q))
            })
            .await
            .map(|r| (*r).clone())
            .ok_or(StatusCode::BAD_GATEWAY)
    }
}

#[derive(Deserialize)]
struct Matches {
    matches: Vec<Match>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Match {
    id: String,
    name: String,
    ics_id: Option<String>,
    towards: Option<String>,
    lat: Option<f64>,
    lon: Option<f64>,
    #[serde(default)]
    modes: Vec<String>,
}

fn search_results(data: Matches, query: &str) -> Vec<Stop> {
    let query = query.to_lowercase().replace(['’', '\''], "");
    let mut hits = data
        .matches
        .into_iter()
        .filter_map(|m| {
            let (lat, lon) = (m.lat?, m.lon?);
            // TfL also indexes National Rail stations throughout Britain.
            let airport = matches!(m.id.as_str(), "920GLGW0" | "920GSTN1" | "910GLUTOAPY");
            if !valid(&m.id)
                || (!airport && (!(51.2..=51.85).contains(&lat) || !(-0.65..=0.35).contains(&lon)))
            {
                return None;
            }
            let code = m
                .ics_id
                .filter(|s| numeric(s))
                .map(|s| format!(":{s}"))
                .unwrap_or_default();
            if m.id.starts_with("HUB") && code.is_empty() {
                return None;
            }
            let category = [
                "tube",
                "elizabeth-line",
                "dlr",
                "overground",
                "national-rail",
                "tram",
                "river-bus",
                "bus",
            ]
            .into_iter()
            .find(|mode| m.modes.iter().any(|s| s == mode))
            .map(str::to_owned);
            // A bay's NaPTAN suffix is not necessarily the letter on its sign.
            let name = match m.towards.as_deref().map(str::trim) {
                Some(direction) if category.as_deref() == Some("bus") && !direction.is_empty() => {
                    format!("{} · mot {direction}", m.name)
                }
                _ => m.name,
            };
            Some(Stop {
                id: format!("{STOP}{}{code}", m.id),
                name,
                lat,
                lon,
                category,
                quay_id: None,
            })
        })
        .collect::<Vec<_>>();
    hits.sort_by_key(|s| {
        let name = s.name.to_lowercase().replace(['’', '\''], "");
        let base = name.split(" · ").next().unwrap_or(&name);
        let station = [
            " underground station",
            " rail station",
            " dlr station",
            " station",
        ]
        .iter()
        .find_map(|suffix| base.strip_suffix(suffix))
        .unwrap_or(base);
        let airport = base
            .strip_prefix("london ")
            .and_then(|s| s.strip_suffix(" airport"));
        let exact = base == query
            || station.split(" & ").any(|part| part == query)
            || airport == Some(query.as_str());
        (
            !exact,
            !base.starts_with(&query),
            s.category.as_deref() == Some("bus"),
        )
    });
    hits.truncate(12);
    hits
}

// Short distances in Greater London. Coordinates are [longitude, latitude].
fn metres(a: [f64; 2], b: [f64; 2]) -> f64 {
    ((b[0] - a[0]) * 69_300.).hypot((b[1] - a[1]) * 111_200.)
}

fn numeric(s: &str) -> bool {
    (1..=12).contains(&s.len()) && s.bytes().all(|c| c.is_ascii_digit())
}
fn valid(s: &str) -> bool {
    (1..=48).contains(&s.len()) && s.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-')
}
fn stop_id(id: &str) -> Option<(&str, Option<&str>)> {
    let s = id.strip_prefix(STOP)?;
    let (point, code) = match s.split_once(':') {
        Some((point, ics)) if numeric(ics) => (point, Some(ics)),
        None => (s, None),
        _ => return None,
    };
    valid(point).then_some((point, code))
}

// TfL planner timestamps are London wall time. Predictions are UTC instants.
fn time(s: &str) -> Option<String> {
    if let Ok(t) = DateTime::parse_from_rfc3339(s) {
        return Some(t.with_timezone(&UK).to_rfc3339());
    }
    let wall = s.parse::<NaiveDateTime>().ok()?;
    let choices = UK.from_local_datetime(&wall);
    let first = choices.earliest()?;
    let last = choices.latest()?;
    let now = Utc::now();
    let closest = [first, last]
        .into_iter()
        .min_by_key(|v| (v.timestamp() - now.timestamp()).abs())?;
    Some(closest.to_rfc3339())
}

#[derive(Deserialize)]
struct Id {
    id: String,
    #[serde(default)]
    map: bool,
}

async fn board(
    Extension(client): Extension<Arc<London>>,
    Query(query): Query<Id>,
) -> Result<Json<Board>, StatusCode> {
    let (point, _) = stop_id(&query.id).ok_or(StatusCode::BAD_REQUEST)?;
    client
        .board(point)
        .await
        .map(Json)
        .ok_or(StatusCode::BAD_GATEWAY)
}
async fn vehicle(
    Extension(client): Extension<Arc<London>>,
    Query(query): Query<Id>,
) -> Result<Json<Board>, StatusCode> {
    client.vehicle(&query.id, query.map).await.map(Json)
}
async fn line(
    Extension(client): Extension<Arc<London>>,
    Query(query): Query<Id>,
) -> Result<Json<LondonLine>, StatusCode> {
    let id = query
        .id
        .strip_prefix(kyss_shared::london::LINE)
        .filter(|s| valid(s))
        .ok_or(StatusCode::BAD_REQUEST)?;
    client
        .line(id)
        .await
        .map(Json)
        .ok_or(StatusCode::BAD_GATEWAY)
}
pub fn router() -> Router<crate::entur::EnturClient> {
    Router::new()
        .route("/london/walk", post(walk::route))
        .route("/london/stop", get(board))
        .route("/london/line", get(line))
        .route("/london/vehicle", get(vehicle))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn local_time_and_utc_predictions_agree_in_summer() {
        assert_eq!(time("2026-07-02T09:00:00"), time("2026-07-02T08:00:00Z"));
        assert_eq!(
            time("2026-12-31T14:00:00").unwrap(),
            "2026-12-31T14:00:00+00:00"
        );
        assert_eq!(time("2026-03-29T01:10:00"), None);
    }
    #[test]
    fn search_ranks_stations_and_distinguishes_bus_bays() {
        let data: Matches = serde_json::from_value(serde_json::json!({"matches":[
            {"id":"490000179B","name":"Piccadilly Circus","lat":51.51,"lon":-0.13,"modes":["bus"],"towards":"Trafalgar Square"},
            {"id":"940GZZLUPCC","name":"Piccadilly Circus Underground Station","lat":51.51,"lon":-0.13,"modes":["tube"]},
            {"id":"910GTEST","name":"Outside London","lat":53,"lon":-0.13},
            {"id":"920GLGW0","name":"London Gatwick Airport","lat":51.15,"lon":-0.18}
        ]})).unwrap();
        let results = search_results(data, "piccadilly circus");
        assert_eq!(results.len(), 3);
        assert_eq!(results[0].category.as_deref(), Some("tube"));
        assert_eq!(results[1].name, "Piccadilly Circus · mot Trafalgar Square");
        assert_eq!(results[2].name, "London Gatwick Airport");
    }
    #[test]
    fn hub_precedes_individual_bus_bays() {
        let data: Matches = serde_json::from_value(serde_json::json!({"matches":[
            {"id":"490000129D","name":"King's Cross Station","lat":51.53,"lon":-0.12,"modes":["bus"]},
            {"id":"HUBKGX","icsId":"1000129","name":"King's Cross & St Pancras International","lat":51.53,"lon":-0.12,"modes":["tube","bus"]}
        ]})).unwrap();
        assert_eq!(
            search_results(data, "kings cross")[0].id,
            "TFL:Stop:HUBKGX:1000129"
        );
    }
    #[test]
    fn only_london_identifiers() {
        assert_eq!(
            stop_id("TFL:Stop:HUBWAT:1000254"),
            Some(("HUBWAT", Some("1000254")))
        );
        for s in [
            "NSR:StopPlace:3",
            "TFL:Stop:../x",
            "TFL:Stop:AB?x=3",
            "TFL:Stop:AB:xx",
        ] {
            assert!(stop_id(s).is_none())
        }
    }
}

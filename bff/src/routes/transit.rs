use crate::{
    entur::{EnturClient, board::stop_id},
    traffic::Cache,
};
use axum::{
    Extension, Json, Router,
    extract::{Query, State},
    http::StatusCode,
    routing::get,
};
use chrono::NaiveDate;
use kyss_shared::{
    TripPattern,
    transit::{Station, Timetable},
};
use serde::Deserialize;
use std::sync::Arc;

#[derive(Deserialize)]
struct Id {
    id: String,
}
#[derive(Deserialize)]
struct Dated {
    id: String,
    date: NaiveDate,
}

struct Stores {
    stops: Cache<String, Station>,
    lines: Cache<(String, NaiveDate), Timetable>,
    runs: Cache<(String, NaiveDate), TripPattern>,
}

fn valid(id: &str, kind: &str) -> bool {
    let mut parts = id.splitn(3, ':');
    id.len() <= 200
        && parts.next().is_some_and(|s| !s.is_empty())
        && parts.next() == Some(kind)
        && parts.next().is_some_and(|s| !s.is_empty())
        && !id.chars().any(char::is_whitespace)
}

async fn station(
    State(api): State<EnturClient>,
    Extension(stores): Extension<Arc<Stores>>,
    Query(q): Query<Id>,
) -> Result<Json<Station>, StatusCode> {
    if !stop_id(&q.id) {
        return Err(StatusCode::BAD_REQUEST);
    }
    stores
        .stops
        .get(q.id.clone(), api.station(&q.id))
        .await
        .map(|v| Json((*v).clone()))
        .ok_or(StatusCode::BAD_GATEWAY)
}
async fn timetable(
    State(api): State<EnturClient>,
    Extension(stores): Extension<Arc<Stores>>,
    Query(q): Query<Dated>,
) -> Result<Json<Timetable>, StatusCode> {
    if !valid(&q.id, "Line") {
        return Err(StatusCode::BAD_REQUEST);
    }
    stores
        .lines
        .get((q.id.clone(), q.date), api.timetable(&q.id, q.date))
        .await
        .map(|v| Json((*v).clone()))
        .ok_or(StatusCode::BAD_GATEWAY)
}
async fn run(
    State(api): State<EnturClient>,
    Extension(stores): Extension<Arc<Stores>>,
    Query(q): Query<Dated>,
) -> Result<Json<TripPattern>, StatusCode> {
    if !valid(&q.id, "ServiceJourney") {
        return Err(StatusCode::BAD_REQUEST);
    }
    stores
        .runs
        .get((q.id.clone(), q.date), api.run(&q.id, q.date))
        .await
        .map(|v| Json((*v).clone()))
        .ok_or(StatusCode::BAD_GATEWAY)
}

pub fn router() -> Router<EnturClient> {
    Router::new()
        .route("/transit/stop", get(station))
        .route("/transit/line", get(timetable))
        .route("/transit/run", get(run))
        .layer(Extension(Arc::new(Stores {
            stops: Cache::new(12, 32, 4),
            lines: Cache::new(240, 12, 2),
            runs: Cache::new(15, 24, 4),
        })))
}

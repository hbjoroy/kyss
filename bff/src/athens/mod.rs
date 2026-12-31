//! Athens data is private. No outbound request is made before an authenticated
//! request, and neither a device fix nor a planned journey enters shared caches.
mod journey;
mod stops;
mod transit;

use crate::traffic::{Cache, read_bounded};
use axum::{
    Json, Router,
    extract::{Query, State},
    http::StatusCode,
    routing::{get, post},
};
use chrono::{DateTime, Utc};
use chrono_tz::Europe::Athens as TZ;
use kyss_shared::{
    Position, Stop,
    athens::{self, LINE, RUN, STOP},
    london::{Board, LondonLine},
};
use serde::{Deserialize, de::DeserializeOwned};
use serde_json::Value;
use std::{
    sync::Arc,
    time::{Duration, Instant},
};
use tokio::sync::Semaphore;
use urlencoding::encode;

struct Athens {
    http: reqwest::Client,
    index: Cache<(), stops::Stations>,
    data: Cache<String, Value>,
    lines: Cache<String, Value>,
    alerts: Cache<(), Value>,
    slots: Semaphore,
    planner: Semaphore,
    times: std::sync::Mutex<std::collections::VecDeque<Instant>>,
}

fn valid(id: &str) -> bool {
    (id.starts_with("oasa:") || id.starts_with("stasy:"))
        && id.len() <= 185
        && !id.contains("..")
        && !id.contains(['/', '\\', '?', '#', '%'])
        && !id.chars().any(char::is_control)
}
fn key<'a>(s: &'a str, prefix: &str) -> Result<&'a str, StatusCode> {
    s.strip_prefix(prefix)
        .filter(|x| valid(x) && (x.contains(":run:") == (prefix == RUN)))
        .ok_or(StatusCode::BAD_REQUEST)
}
fn time(epoch: i64) -> Option<String> {
    Some(
        DateTime::from_timestamp(epoch, 0)?
            .with_timezone(&TZ)
            .to_rfc3339(),
    )
}
fn shape(data: &Value) -> Option<String> {
    let pts = data.as_array()?;
    if !(2..=12000).contains(&pts.len()) {
        return None;
    }
    let points = pts
        .iter()
        .map(|p| Some([p[1].as_f64()?, p[0].as_f64()?]))
        .collect::<Option<Vec<_>>>()?;
    crate::traffic::geometry::encode(points.into_iter())
}
fn text<'a>(v: &'a Value, k: &str) -> &'a str {
    v[k].as_str().unwrap_or_default()
}
fn code(line: &str) -> String {
    line.split_once(':').map_or(line, |x| x.1).replace('Χ', "X")
}
impl Athens {
    fn new() -> Self {
        Self {
            http: reqwest::Client::builder()
                .redirect(reqwest::redirect::Policy::none())
                .build()
                .expect("Staseis client"),
            index: Cache::new(3600, 1, 1),
            data: Cache::new(15, 24, 5).keep_while(|data: &Value| {
                data["next_update_at"].as_i64().is_some_and(|next| {
                    let wait = next.saturating_sub(Utc::now().timestamp());
                    (1..=300).contains(&wait)
                })
            }),
            lines: Cache::new(3600, 10, 3),
            alerts: Cache::new(300, 1, 1),
            slots: Semaphore::new(7),
            planner: Semaphore::new(1),
            times: Default::default(),
        }
    }
    async fn get<T: DeserializeOwned>(
        &self,
        path: &str,
        params: &[(&str, &str)],
        max: usize,
    ) -> Option<T> {
        let _slot = self.slots.try_acquire().ok()?;
        {
            let mut q = self.times.lock().ok()?;
            while q
                .front()
                .is_some_and(|t| t.elapsed() >= Duration::from_secs(10))
            {
                q.pop_front();
            }
            if q.len() >= 25 {
                return None;
            }
            q.push_back(Instant::now());
        }
        let req = self
            .http
            .get(format!("https://transit.haroldpoi.dev/v2/{path}"))
            .query(params)
            .timeout(Duration::from_secs(6))
            .header("User-Agent", "Kyss/0.2 (private Athens pilot)");
        read_bounded(req, max).await
    }
    async fn read(&self, path: &str) -> Option<Arc<Value>> {
        let cache = if path.starts_with("lines/") && !path.ends_with("/vehicles") {
            &self.lines
        } else {
            &self.data
        };
        cache.get(path.into(), self.get(path, &[], 1_200_000)).await
    }
    async fn run(&self, id: &str) -> Option<Arc<Value>> {
        if !valid(id) || !id.contains(":run:") {
            return None;
        }
        self.read(&format!("runs/{}", encode(id))).await
    }
}
#[derive(Deserialize)]
struct Search {
    q: String,
}
#[derive(Deserialize)]
struct Id {
    id: String,
}

async fn search(
    State(a): State<Arc<Athens>>,
    Query(p): Query<Search>,
) -> Result<Json<Vec<athens::Suggestion>>, StatusCode> {
    if p.q.trim().chars().count() < 2 || p.q.len() > 120 {
        return Err(StatusCode::BAD_REQUEST);
    }
    let idx = a.stations().await?;
    Ok(Json(stops::matches(&idx, p.q.trim())))
}

pub(crate) fn api() -> Router {
    Router::new()
        .route("/stops/search", get(search))
        .route("/journey", post(journey::plan))
        .route("/stop", get(transit::board))
        .route("/line", get(transit::line))
        .route("/vehicle", get(transit::run))
        .route("/vehicles", post(transit::positions))
        .with_state(Arc::new(Athens::new()))
}

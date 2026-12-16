//! On-demand public transport views, each keyed by the identity supplied by Entur.
mod run;
mod station;
mod timetable;

use super::{ET_CLIENT_NAME, EnturClient, notices};
use crate::traffic::read_bounded;
use kyss_shared::{LineSummary, transit::Place};
use serde::{Deserialize, de::DeserializeOwned};
use serde_json::{Value, json};
use std::time::Duration;

#[derive(Deserialize)]
struct Response<T> {
    data: Option<T>,
}

impl EnturClient {
    async fn transit_query<T: DeserializeOwned>(
        &self,
        query: &str,
        variables: Value,
        limit: usize,
    ) -> Option<T> {
        let request = self
            .http
            .post("https://api.entur.io/journey-planner/v3/graphql")
            .header("ET-Client-Name", ET_CLIENT_NAME)
            .timeout(Duration::from_secs(10))
            .json(&json!({"query":query,"variables":variables}));
        read_bounded::<Response<T>>(request, limit).await?.data
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Line {
    id: String,
    public_code: Option<String>,
    name: Option<String>,
    transport_mode: String,
}
impl Line {
    fn summary(self) -> LineSummary {
        LineSummary {
            id: self.id,
            public_code: self.public_code.unwrap_or_default(),
            name: self.name.unwrap_or_default(),
        }
    }
}
#[derive(Deserialize)]
struct Stop {
    id: String,
    name: String,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Quay {
    latitude: f64,
    longitude: f64,
    stop_place: Stop,
}
impl From<Quay> for Place {
    fn from(q: Quay) -> Self {
        Self {
            id: q.stop_place.id,
            name: q.stop_place.name,
            point: [q.longitude, q.latitude],
        }
    }
}
#[derive(Deserialize)]
struct Shape {
    points: Option<String>,
}

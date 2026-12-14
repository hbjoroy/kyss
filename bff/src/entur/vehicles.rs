use super::{ET_CLIENT_NAME, EnturClient};
use chrono::{DateTime, NaiveDate, Utc};
use serde::{Deserialize, Serialize};
use std::time::Duration;

const URL: &str = "https://api.entur.io/realtime/v2/vehicles/graphql";
const QUERY: &str = r#"
query Positions($trips: [ServiceJourneyIdAndDate]) {
  vehicles(serviceJourneyIdAndDates: $trips, monitored: true, maxDataAge: "PT90S") {
    serviceJourney { id }
    location { latitude longitude }
    lastUpdated
    expiration
    vehicleStatus
  }
}"#;

#[derive(Deserialize, Serialize)]
pub struct TripKey {
    pub id: String,
    pub date: NaiveDate,
}

#[derive(Deserialize)]
struct Response {
    data: Option<Data>,
}

#[derive(Deserialize)]
struct Data {
    vehicles: Vec<Update>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Update {
    service_journey: Option<Journey>,
    location: Option<Location>,
    last_updated: Option<DateTime<Utc>>,
    expiration: Option<DateTime<Utc>>,
    vehicle_status: Option<String>,
}

#[derive(Deserialize)]
struct Journey {
    id: String,
}

#[derive(Deserialize)]
struct Location {
    latitude: f64,
    longitude: f64,
}

#[derive(Serialize)]
pub struct Position {
    id: String,
    latitude: f64,
    longitude: f64,
    updated_ms: i64,
    valid_until_ms: i64,
}

fn current(update: Update, trips: &[TripKey], now: i64) -> Option<Position> {
    let id = update.service_journey?.id;
    let location = update.location?;
    let updated_ms = update.last_updated?.timestamp_millis();
    let limit = updated_ms + 90_000;
    let valid_until_ms = update
        .expiration
        .map_or(limit, |t| t.timestamp_millis().min(limit));
    if !trips.iter().any(|trip| trip.id == id)
        || matches!(
            update.vehicle_status.as_deref(),
            Some("COMPLETED" | "CANCELLED")
        )
        || updated_ms > now + 5_000
        || valid_until_ms <= now
        || !(-90.0..=90.0).contains(&location.latitude)
        || !(-180.0..=180.0).contains(&location.longitude)
        || (location.latitude == 0.0 && location.longitude == 0.0)
    {
        return None;
    }
    Some(Position {
        id,
        latitude: location.latitude,
        longitude: location.longitude,
        updated_ms,
        valid_until_ms,
    })
}

impl EnturClient {
    pub async fn positions(&self, trips: &[TripKey]) -> Result<Vec<Position>, reqwest::Error> {
        let response = self
            .http
            .post(URL)
            .header("ET-Client-Name", ET_CLIENT_NAME)
            .timeout(Duration::from_secs(5))
            .json(&serde_json::json!({"query": QUERY, "variables": {"trips": trips}}))
            .send()
            .await?
            .error_for_status()?
            .json::<Response>()
            .await?;
        let now = Utc::now().timestamp_millis();
        let mut positions = response
            .data
            .into_iter()
            .flat_map(|data| data.vehicles)
            .filter_map(|update| current(update, trips, now))
            .collect::<Vec<_>>();
        positions.sort_unstable_by(|a, b| a.id.cmp(&b.id).then(b.updated_ms.cmp(&a.updated_ms)));
        positions.dedup_by(|a, b| a.id == b.id);
        Ok(positions)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn sample() -> (Vec<TripKey>, Update, i64) {
        let id = "SKY:ServiceJourney:123".to_owned();
        let now = Utc::now();
        let update = Update {
            service_journey: Some(Journey { id: id.clone() }),
            location: Some(Location {
                latitude: 60.35,
                longitude: 5.32,
            }),
            last_updated: Some(now),
            expiration: None,
            vehicle_status: Some("IN_PROGRESS".into()),
        };
        (
            vec![TripKey {
                id,
                date: now.date_naive(),
            }],
            update,
            now.timestamp_millis(),
        )
    }

    #[test]
    fn only_fresh_positions_on_the_requested_run() {
        let (trips, update, now) = sample();
        assert_eq!(
            current(update, &trips, now).unwrap().valid_until_ms,
            now + 90_000
        );
        let (_, update, _) = sample();
        assert!(current(update, &[], now).is_none());
        let (_, update, then) = sample();
        assert!(current(update, &trips, then + 90_000).is_none());
        let (_, mut update, _) = sample();
        update.expiration = DateTime::from_timestamp_millis(now);
        assert!(current(update, &trips, now).is_none());
    }

    #[test]
    fn rejects_cancelled_and_invalid_updates() {
        let (trips, mut update, now) = sample();
        update.vehicle_status = Some("CANCELLED".into());
        assert!(current(update, &trips, now).is_none());
        let (_, mut update, _) = sample();
        update.location.as_mut().unwrap().latitude = 99.0;
        assert!(current(update, &trips, now).is_none());
    }
}

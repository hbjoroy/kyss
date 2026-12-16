use super::{
    EnturClient,
    notices::{self, Situation, seconds},
};
use chrono::{Duration, Utc};
use kyss_shared::transit::{Station, Visit};
use serde::Deserialize;
use serde_json::json;
use std::collections::HashSet;

// Independent windows prevent a busy hub's earlier buses from displacing future ones.
const QUERY: &str = r#"
query Station($id:String!, $before:DateTime!, $now:DateTime!) {
  stopPlace(id:$id) {
    name
    previous: estimatedCalls(startTime:$before, timeRange:300, numberOfDepartures:120, arrivalDeparture:both, includeCancelledTrips:true, filters:[{select:[{transportModes:[{transportMode:bus},{transportMode:coach}]}]}]) { ...stopTime }
    next: estimatedCalls(startTime:$now, timeRange:900, numberOfDepartures:240, arrivalDeparture:both, includeCancelledTrips:true, filters:[{select:[{transportModes:[{transportMode:bus},{transportMode:coach}]}]}]) { ...stopTime }
  }
}
fragment stopTime on EstimatedCall { aimedArrivalTime expectedArrivalTime actualArrivalTime aimedDepartureTime expectedDepartureTime actualDepartureTime cancellation date realtime stopPositionInPattern forBoarding forAlighting notExpectedDeparture notExpectedArrival quay {publicCode} destinationDisplay {frontText} serviceJourney{id line{publicCode id} situations{...bulletin}} situations{...bulletin} }
"#;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Data {
    stop_place: Option<Board>,
}
#[derive(Deserialize)]
struct Board {
    name: String,
    previous: Vec<Call>,
    next: Vec<Call>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Call {
    service_journey: Run,
    date: String,
    stop_position_in_pattern: usize,
    quay: Platform,
    destination_display: Option<Display>,
    aimed_departure_time: Option<String>,
    expected_departure_time: Option<String>,
    actual_departure_time: Option<String>,
    aimed_arrival_time: Option<String>,
    expected_arrival_time: Option<String>,
    actual_arrival_time: Option<String>,
    realtime: bool,
    cancellation: bool,
    for_boarding: bool,
    for_alighting: bool,
    not_expected_departure: Option<bool>,
    not_expected_arrival: Option<bool>,
    #[serde(default)]
    situations: Vec<Situation>,
}
#[derive(Deserialize)]
struct Run {
    id: String,
    line: Platform,
    #[serde(default)]
    situations: Vec<Situation>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Platform {
    public_code: Option<String>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Display {
    front_text: Option<String>,
}

impl Call {
    fn visit(self, now: i64) -> Option<Visit> {
        let alight_only = !self.for_boarding && self.for_alighting;
        let arrived = self.actual_arrival_time.is_some();
        let (scheduled, expected, actual, skipped) = if alight_only {
            (
                self.aimed_arrival_time?,
                self.expected_arrival_time.clone(),
                self.actual_arrival_time,
                self.not_expected_arrival,
            )
        } else {
            (
                self.aimed_departure_time?,
                self.expected_departure_time,
                self.actual_departure_time,
                self.not_expected_departure,
            )
        };
        let time = actual.as_ref().or(expected.as_ref()).unwrap_or(&scheduled);
        let delta = seconds(time)? - now;
        if !(-300..=900).contains(&delta) {
            return None;
        }
        let run = self.service_journey;
        let info = notices::relevant(
            run.situations.iter().chain(&self.situations),
            &run.id,
            &self.date,
            time,
            time,
        );
        let cancelled = self.cancellation || info.cancelled || skipped == Some(true);
        if !cancelled && !self.for_boarding && !self.for_alighting {
            return None;
        }
        Some(Visit {
            journey: run.id,
            date: self.date,
            index: self.stop_position_in_pattern,
            code: run.line.public_code.unwrap_or_else(|| "Buss".to_owned()),
            destination: self
                .destination_display
                .and_then(|d| d.front_text)
                .unwrap_or_default(),
            platform: self.quay.public_code.filter(|s| !s.is_empty()),
            time: time.clone(),
            scheduled,
            actual: actual.is_some(),
            arrived,
            alight_only,
            expected_arrival: self.expected_arrival_time,
            realtime: self.realtime && expected.is_some(),
            cancelled,
            notices: info.messages,
        })
    }
}

impl EnturClient {
    pub async fn station(&self, id: &str) -> Option<Station> {
        let now = Utc::now();
        let vars = json!({"id":id,"now":now.to_rfc3339(),"before":(now-Duration::minutes(5)).to_rfc3339()});
        let b = self
            .transit_query::<Data>(&format!("{QUERY}{}", notices::FIELDS), vars, 1_500_000)
            .await?
            .stop_place?;
        let truncated = b.previous.len() >= 120 || b.next.len() >= 240;
        let mut seen = HashSet::new();
        let mut visits: Vec<_> = b
            .next
            .into_iter()
            .chain(b.previous)
            .filter_map(|c| c.visit(now.timestamp()))
            .filter(|c| seen.insert((c.journey.clone(), c.date.clone(), c.index)))
            .collect();
        visits.sort_by_key(|v| seconds(&v.time));
        Some(Station {
            name: b.name,
            visits,
            truncated,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn visit(actual: Option<&str>, at: &str, board: bool) -> Option<Visit> {
        let call:Call=serde_json::from_value(json!({
            "serviceJourney":{"id":"a","line":{"publicCode":"3"}},"date":"2026-12-16","quay":{"publicCode":"B"},
            "stopPositionInPattern":2,"aimedDepartureTime":"2026-12-16T06:00:00Z","expectedDepartureTime":"2026-12-16T06:10:00Z",
            "actualDepartureTime":actual,"actualArrivalTime":"2026-12-16T06:04:00Z","aimedArrivalTime":"2026-12-16T06:03:00Z",
            "forBoarding":board,"forAlighting":true,"realtime":true,"cancellation":false
        })).unwrap();
        call.visit(seconds(at).unwrap())
    }
    #[test]
    fn use_observed_times_and_preserve_the_five_minute_cutoff() {
        let actual = Some("2026-12-16T06:05:00Z");
        assert!(visit(actual, "2026-12-16T06:10:00Z", true).unwrap().actual);
        assert!(visit(actual, "2026-12-16T06:10:01Z", true).is_none());
        assert!(!visit(None, "2026-12-16T06:09:00Z", true).unwrap().actual);
        let end = visit(None, "2026-12-16T06:08:00Z", false).unwrap();
        assert!(end.actual && end.alight_only);
        assert_eq!(end.time, "2026-12-16T06:04:00Z");
    }
}

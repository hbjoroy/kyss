//! A stop board also sees buses the journey planner did not select.
//! Check the actual sequence after boarding, not just a line number or a headsign.
use super::{
    ET_CLIENT_NAME, EnturClient,
    notices::{self, Situation, seconds},
};
use crate::traffic::{Cache, read_json};
use chrono::{Duration, Utc};
use kyss_shared::BoardCall;
use serde::Deserialize;

const QUERY: &str = r#"
query Board($stop: String!, $since: DateTime!) {
  stopPlace(id: $stop) {
    estimatedCalls(timeRange: 1200, numberOfDepartures: 45, includeCancelledTrips: true,
        filters: [{select: [{transportModes: [{transportMode: bus}, {transportMode: coach}]}]}]) {
      ...boardCall
    }
    previous: estimatedCalls(startTime: $since, timeRange: 1200, numberOfDepartures: 20, includeCancelledTrips: true,
        filters: [{select: [{transportModes: [{transportMode: bus}, {transportMode: coach}]}]}]) {
      ...boardCall
    }
  }
}
fragment boardCall on EstimatedCall {
      aimedDepartureTime expectedDepartureTime actualDepartureTime date
      realtime cancellation forBoarding stopPositionInPattern
      notExpectedDeparture predictionInaccurate
      quay { publicCode }
      destinationDisplay { frontText }
      situations { ...bulletin }
      serviceJourney {
        id line { publicCode transportMode }
        situations { ...bulletin }
      }
      serviceJourneyEstimatedCalls {
        next(count: 50) {
          quay { stopPlace { id } }
          cancellation forAlighting expectedArrivalTime notExpectedArrival
        }
      }
}"#;

#[derive(Deserialize)]
struct Reply {
    data: Option<Data>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Data {
    stop_place: Option<Board>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Board {
    estimated_calls: Vec<Call>,
    previous: Vec<Call>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Call {
    aimed_departure_time: String,
    expected_departure_time: Option<String>,
    actual_departure_time: Option<String>,
    not_expected_departure: Option<bool>,
    prediction_inaccurate: Option<bool>,
    date: String,
    realtime: bool,
    cancellation: bool,
    for_boarding: bool,
    stop_position_in_pattern: usize,
    quay: Quay,
    destination_display: Option<Destination>,
    service_journey: Run,
    service_journey_estimated_calls: Option<Following>,
    #[serde(default)]
    situations: Vec<Situation>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Quay {
    public_code: Option<String>,
    stop_place: Option<Stop>,
}
#[derive(Deserialize)]
struct Stop {
    id: String,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Destination {
    front_text: Option<String>,
}
#[derive(Deserialize)]
struct Run {
    id: String,
    line: Line,
    #[serde(default)]
    situations: Vec<Situation>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Line {
    public_code: Option<String>,
    transport_mode: String,
}
#[derive(Deserialize)]
struct Following {
    next: Vec<Visit>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Visit {
    quay: Quay,
    cancellation: bool,
    for_alighting: bool,
    expected_arrival_time: Option<String>,
    not_expected_arrival: Option<bool>,
}

impl Call {
    fn serving(&self, to: &str, now: i64) -> Option<BoardCall> {
        let run = &self.service_journey;
        if !matches!(run.line.transport_mode.as_str(), "bus" | "coach")
            || self.actual_departure_time.is_some()
        {
            return None;
        }
        let next = &self.service_journey_estimated_calls.as_ref()?.next;
        let dest = next.iter().find(|c| {
            c.quay.stop_place.as_ref().is_some_and(|s| s.id == to)
                && (c.for_alighting || c.cancellation)
        })?;
        let planned = &self.aimed_departure_time;
        let expected = self.expected_departure_time.as_ref().unwrap_or(planned);
        let info = notices::relevant(
            run.situations.iter().chain(&self.situations),
            &run.id,
            &self.date,
            expected,
            dest.expected_arrival_time.as_ref().unwrap_or(expected),
        );
        let cancelled = self.cancellation || dest.cancellation || info.cancelled;
        let delta = seconds(expected)? - now;
        if delta > 20 * 60
            || (cancelled && delta < -20 * 60)
            || (!cancelled
                && (delta < 0
                    || !self.for_boarding
                    || !dest.for_alighting
                    || self.not_expected_departure == Some(true)
                    || dest.not_expected_arrival == Some(true)
                    || self.prediction_inaccurate == Some(true)))
        {
            return None;
        }
        Some(BoardCall {
            journey: run.id.clone(),
            date: self.date.clone(),
            index: self.stop_position_in_pattern,
            line: run.line.public_code.clone()?,
            headsign: self
                .destination_display
                .as_ref()
                .and_then(|d| d.front_text.clone())
                .unwrap_or_default(),
            platform: self.quay.public_code.clone(),
            planned: planned.clone(),
            expected: expected.clone(),
            arrival: dest.expected_arrival_time.clone(),
            cancelled,
            realtime: self.realtime && self.expected_departure_time.is_some(),
            notices: info.messages,
        })
    }
}

pub type Boards = Cache<String, Board>;
pub fn stop_id(s: &str) -> bool {
    s.strip_prefix("NSR:StopPlace:").is_some_and(|id| {
        !id.is_empty() && id.len() <= 12 && id.bytes().all(|b| b.is_ascii_digit())
    })
}
impl EnturClient {
    pub async fn board(&self, cache: &Boards, from: &str, to: &str) -> Option<Vec<BoardCall>> {
        // Entur orders by expected time, including delayed services. A separate
        // lookback keeps recent cancellations without crowding out arrivals at busy hubs.
        let board = cache
            .get(from.to_owned(), async {
                let since = (Utc::now() - Duration::minutes(20)).to_rfc3339();
                let query = format!("{QUERY}{}", notices::FIELDS);
                let payload =
                    serde_json::json!({"query":query,"variables":{"stop":from,"since":since}});
                let reply: Reply = read_json(
                    self.http
                        .post("https://api.entur.io/journey-planner/v3/graphql")
                        .header("ET-Client-Name", ET_CLIENT_NAME)
                        .timeout(std::time::Duration::from_secs(4))
                        .json(&payload),
                )
                .await?;
                reply.data?.stop_place
            })
            .await?;
        let now = Utc::now().timestamp();
        let mut seen = std::collections::HashSet::new();
        Some(
            board
                .estimated_calls
                .iter()
                .chain(&board.previous)
                .filter(|c| {
                    seen.insert((&c.service_journey.id, &c.date, c.stop_position_in_pattern))
                })
                .filter_map(|c| c.serving(to, now))
                .collect(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn delayed() -> Call {
        serde_json::from_value(serde_json::json!({
            "aimedDepartureTime":"2026-12-15T06:48:00+01:00","expectedDepartureTime":"2026-12-15T06:54:00+01:00",
            "date":"2026-12-15","realtime":true,"cancellation":false,"forBoarding":true,
            "stopPositionInPattern":5,"quay":{"publicCode":"B"},
            "serviceJourney":{"id":"a","line":{"publicCode":"10","transportMode":"bus"}},
            "serviceJourneyEstimatedCalls":{"next":[{"quay":{"stopPlace":{"id":"B"}},"forAlighting":true,
                "cancellation":false,"expectedArrivalTime":"2026-12-15T07:09:00+01:00"}]}
        })).unwrap()
    }

    #[test]
    fn delayed_bus_must_allow_boarding_and_reach_the_right_stop() {
        let mut c = delayed();
        let now = seconds("2026-12-15T06:52:00+01:00").unwrap();
        assert!(c.serving("B", now).is_some());
        assert!(c.serving("X", now).is_none());
        assert!(c.serving("B", now + 121).is_none());
        c.for_boarding = false;
        assert!(c.serving("B", now).is_none());
        c.for_boarding = true;
        c.prediction_inaccurate = Some(true);
        assert!(c.serving("B", now).is_none());
        c.prediction_inaccurate = Some(false);
        c.service_journey_estimated_calls.as_mut().unwrap().next[0].for_alighting = false;
        assert!(c.serving("B", now).is_none());
        c.service_journey_estimated_calls.as_mut().unwrap().next[0].cancellation = true;
        assert!(c.serving("B", now).unwrap().cancelled);
        c.actual_departure_time = Some("2026-12-15T06:51:00+01:00".into());
        assert!(c.serving("B", now).is_none());
    }
}

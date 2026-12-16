use super::{
    EnturClient, Line, Quay, Shape,
    notices::{self, Situation, seconds},
};
use chrono::NaiveDate;
use kyss_shared::{Boarding, IntermediateStop, Leg, TransportMode, TripPattern};
use serde::Deserialize;
use serde_json::json;

const QUERY: &str = r#"
query Bus($id:String!, $date:Date!) {
  serviceJourney(id:$id) {
    line {id publicCode name transportMode}
    pointsOnLink {points}
    situations {...bulletin}
    estimatedCalls(date:$date) {
      date quay {latitude longitude stopPlace {id name}}
      aimedArrivalTime expectedArrivalTime actualArrivalTime
      aimedDepartureTime expectedDepartureTime actualDepartureTime
      stopPositionInPattern realtime cancellation
    }
  }
}"#;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Data {
    service_journey: Option<Run>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Run {
    line: Line,
    points_on_link: Option<Shape>,
    estimated_calls: Vec<Call>,
    #[serde(default)]
    situations: Vec<Situation>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Call {
    date: NaiveDate,
    quay: Quay,
    aimed_arrival_time: Option<String>,
    expected_arrival_time: Option<String>,
    actual_arrival_time: Option<String>,
    aimed_departure_time: Option<String>,
    expected_departure_time: Option<String>,
    actual_departure_time: Option<String>,
    stop_position_in_pattern: usize,
    realtime: bool,
    cancellation: bool,
}
impl From<Call> for IntermediateStop {
    fn from(c: Call) -> Self {
        Self {
            stop_id: Some(c.quay.stop_place.id),
            name: c.quay.stop_place.name,
            position: Some([c.quay.longitude, c.quay.latitude]),
            realtime: Some(c.realtime),
            cancelled: c.cancellation,
            index: Some(c.stop_position_in_pattern),
            expected_departure: c.actual_departure_time.or(c.expected_departure_time),
            aimed_departure: c.aimed_departure_time,
            expected_arrival: c.actual_arrival_time.or(c.expected_arrival_time),
            aimed_arrival: c.aimed_arrival_time,
        }
    }
}

impl EnturClient {
    pub async fn run(&self, id: &str, date: NaiveDate) -> Option<TripPattern> {
        let r = self
            .transit_query::<Data>(
                &format!("{QUERY}{}", notices::FIELDS),
                json!({"id":id,"date":date}),
                1_500_000,
            )
            .await?
            .service_journey?;
        let mode = match r.line.transport_mode.as_str() {
            "bus" => TransportMode::Bus,
            "coach" => TransportMode::Coach,
            _ => return None,
        };
        let mut calls = r.estimated_calls.into_iter();
        let start = calls.next()?;
        let end = calls.next_back()?;
        if start.date != date || end.date != date {
            return None;
        }
        let start_time = start
            .actual_departure_time
            .or(start.expected_departure_time)
            .or_else(|| start.aimed_departure_time.clone())?;
        let end_time = end
            .actual_arrival_time
            .or(end.expected_arrival_time)
            .or_else(|| end.aimed_arrival_time.clone())?;
        let info = notices::relevant(
            r.situations.iter(),
            id,
            &date.to_string(),
            &start_time,
            &end_time,
        );
        let leg = Leg {
            mode,
            line: Some(r.line.summary()),
            service_journey_id: Some(id.into()),
            service_date: Some(date.to_string()),
            boarding: Some(Boarding {
                index: start.stop_position_in_pattern,
                expected_arrival: start.expected_arrival_time,
                realtime: start.realtime,
                approach: None,
            }),
            from_id: Some(start.quay.stop_place.id),
            from_name: start.quay.stop_place.name,
            from_lon: start.quay.longitude,
            from_lat: start.quay.latitude,
            to_id: Some(end.quay.stop_place.id),
            destination: Some(end.quay.stop_place.name.clone()),
            to_name: end.quay.stop_place.name,
            to_lon: end.quay.longitude,
            to_lat: end.quay.latitude,
            expected_start: start_time.clone(),
            expected_end: end_time.clone(),
            aimed_start: start.aimed_departure_time,
            aimed_end: end.aimed_arrival_time,
            polyline: r.points_on_link.and_then(|p| p.points),
            intermediate_stops: calls.map(Into::into).collect(),
            cancelled: info.cancelled || (start.cancellation && end.cancellation),
            notices: info.messages,
            roads: vec![],
        };
        Some(TripPattern {
            duration: (seconds(&end_time)? - seconds(&start_time)?).max(0),
            start_time,
            end_time,
            legs: vec![leg],
        })
    }
}

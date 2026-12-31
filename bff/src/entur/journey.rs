use super::{
    ET_CLIENT_NAME, EnturClient,
    notices::{self, Situation},
};
use kyss_shared::{
    Boarding, IntermediateStop, JourneyOrigin, JourneyRequest, JourneyResult, Leg, LineSummary,
    TransportMode, TripPattern,
};
use serde::{Deserialize, Serialize};

const JOURNEY_PLANNER_URL: &str = "https://api.entur.io/journey-planner/v3/graphql";

/// GraphQL query for trip planning
const TRIP_QUERY: &str = r#"
query Trip($from: Location!, $to: Location!, $dateTime: DateTime, $numTripPatterns: Int, $transferSlack: Int, $geometry: Boolean!) {
  trip(
    from: $from
    to: $to
    dateTime: $dateTime
    numTripPatterns: $numTripPatterns
    transferSlack: $transferSlack
  ) {
    tripPatterns {
      startTime
      endTime
      duration
      legs {
        mode
        serviceDate
        situations { ...bulletin }
        pointsOnLink @include(if: $geometry) { points }
        fromPlace {
          name
          latitude
          longitude
        }
        toPlace {
          name
          latitude
          longitude
        }
        expectedStartTime
        expectedEndTime
        aimedStartTime
        aimedEndTime
        line {
          id
          publicCode
          name
        }
        serviceJourney {
          id
          situations { ...bulletin }
        }
        toEstimatedCall { quay { stopPlace { id name } } cancellation situations { ...bulletin } }
        fromEstimatedCall {
          quay { stopPlace { id name } }
          cancellation
          situations { ...bulletin }
          expectedArrivalTime
          stopPositionInPattern
          realtime
          destinationDisplay {
            frontText
          }
        }
        intermediateEstimatedCalls {
          quay {
            latitude @include(if: $geometry)
            longitude @include(if: $geometry)
            stopPlace {
              id
              name
            }
          }
          aimedArrivalTime
          expectedArrivalTime
          aimedDepartureTime
          expectedDepartureTime
        }
      }
    }
  }
}
"#;

#[derive(Serialize)]
struct GraphQLRequest {
    query: String,
    variables: TripVariables,
}

#[derive(Serialize)]
struct TripVariables {
    from: LocationInput,
    to: LocationInput,
    #[serde(rename = "dateTime", skip_serializing_if = "Option::is_none")]
    date_time: Option<String>,
    #[serde(rename = "numTripPatterns", skip_serializing_if = "Option::is_none")]
    num_trip_patterns: Option<u32>,
    #[serde(rename = "transferSlack", skip_serializing_if = "Option::is_none")]
    transfer_slack: Option<u32>,
    geometry: bool,
}

#[derive(Serialize)]
#[serde(untagged)]
enum LocationInput {
    Place { place: String },
    Point { coordinates: kyss_shared::Position },
}

impl LocationInput {
    fn fixed(place: String) -> Self {
        match kyss_shared::places::point(&place) {
            Some(coordinates) => Self::Point { coordinates },
            None => Self::Place { place },
        }
    }
}

// --- GraphQL response types (internal to BFF) ---

#[derive(Deserialize)]
struct GraphQLResponse {
    data: Option<TripData>,
    errors: Option<Vec<GraphQLError>>,
}

#[derive(Deserialize)]
struct GraphQLError {
    message: String,
}

#[derive(Deserialize)]
struct TripData {
    trip: TripResult,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct TripResult {
    trip_patterns: Vec<RawTripPattern>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawTripPattern {
    start_time: String,
    end_time: String,
    duration: i64,
    legs: Vec<RawLeg>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawLeg {
    #[serde(default)]
    situations: Vec<Situation>,
    to_estimated_call: Option<RawEstimatedCall>,
    mode: String,
    points_on_link: Option<RawPath>,
    service_date: Option<String>,
    from_place: RawPlace,
    to_place: RawPlace,
    expected_start_time: String,
    expected_end_time: String,
    aimed_start_time: Option<String>,
    aimed_end_time: Option<String>,
    line: Option<RawLine>,
    service_journey: Option<RawServiceJourney>,
    from_estimated_call: Option<RawEstimatedCall>,
    intermediate_estimated_calls: Option<Vec<RawIntermediateCall>>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawEstimatedCall {
    quay: Option<RawQuay>,
    cancellation: Option<bool>,
    #[serde(default)]
    situations: Vec<Situation>,
    stop_position_in_pattern: Option<usize>,
    expected_arrival_time: Option<String>,
    realtime: Option<bool>,
    destination_display: Option<RawDestination>,
}

#[derive(Deserialize)]
struct RawPath {
    points: Option<String>,
}

#[derive(Deserialize)]
struct RawPlace {
    name: String,
    latitude: f64,
    longitude: f64,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawLine {
    id: String,
    public_code: String,
    name: String,
}

#[derive(Deserialize)]
struct RawServiceJourney {
    #[serde(default)]
    situations: Vec<Situation>,
    id: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawDestination {
    front_text: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawIntermediateCall {
    quay: RawQuay,
    aimed_arrival_time: Option<String>,
    expected_arrival_time: Option<String>,
    aimed_departure_time: Option<String>,
    expected_departure_time: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawQuay {
    latitude: Option<f64>,
    longitude: Option<f64>,
    stop_place: RawStopPlace,
}

#[derive(Deserialize)]
struct RawStopPlace {
    id: String,
    name: String,
}

fn parse_mode(s: &str) -> TransportMode {
    match s.to_lowercase().as_str() {
        "bus" => TransportMode::Bus,
        "tram" => TransportMode::Tram,
        "rail" => TransportMode::Rail,
        "metro" => TransportMode::Metro,
        "water" => TransportMode::Water,
        "air" => TransportMode::Air,
        "coach" => TransportMode::Coach,
        "foot" => TransportMode::Foot,
        _ => TransportMode::Unknown,
    }
}

impl EnturClient {
    pub async fn plan_journey(&self, req: JourneyRequest) -> Result<JourneyResult, String> {
        let request = GraphQLRequest {
            query: format!("{TRIP_QUERY}{}", notices::FIELDS),
            variables: TripVariables {
                from: match req.from {
                    JourneyOrigin::Stop(place) => LocationInput::fixed(place),
                    JourneyOrigin::Position(coordinates) => LocationInput::Point { coordinates },
                },
                to: LocationInput::fixed(req.to),
                date_time: req.date_time,
                num_trip_patterns: req.num_results.or(Some(5)),
                transfer_slack: req.min_transfer_minutes.map(|m| m * 60),
                geometry: req.include_geometry || req.include_traffic,
            },
        };

        let resp = self
            .http
            .post(JOURNEY_PLANNER_URL)
            .header("ET-Client-Name", ET_CLIENT_NAME)
            .header("Content-Type", "application/json")
            .json(&request)
            .send()
            .await
            .map_err(|e| format!("Journey planner request failed: {}", e))?;

        let gql_resp: GraphQLResponse = resp
            .json()
            .await
            .map_err(|e| format!("Journey planner parse failed: {}", e))?;

        if gql_resp.data.is_none()
            && let Some(errors) = gql_resp.errors
        {
            let msgs: Vec<String> = errors.into_iter().map(|e| e.message).collect();
            return Err(format!("GraphQL errors: {}", msgs.join(", ")));
        }

        let data = gql_resp.data.ok_or("No data in journey planner response")?;

        let trip_patterns = data
            .trip
            .trip_patterns
            .into_iter()
            .map(|tp| TripPattern {
                start_time: tp.start_time,
                end_time: tp.end_time,
                duration: tp.duration,
                legs: tp
                    .legs
                    .into_iter()
                    .map(|leg| {
                        let calls = leg.from_estimated_call.iter().chain(&leg.to_estimated_call);
                        let info = notices::relevant(
                            leg.service_journey
                                .iter()
                                .flat_map(|j| &j.situations)
                                .chain(&leg.situations)
                                .chain(calls.clone().flat_map(|c| &c.situations)),
                            leg.service_journey.as_ref().map_or("", |sj| &sj.id),
                            leg.service_date.as_deref().unwrap_or_default(),
                            &leg.expected_start_time,
                            &leg.expected_end_time,
                        );
                        let cancelled = info.cancelled
                            || calls.into_iter().any(|c| c.cancellation == Some(true));
                        let stop_id = |call: &RawEstimatedCall| {
                            call.quay.as_ref().map(|q| q.stop_place.id.clone())
                        };
                        Leg {
                            from_id: leg.from_estimated_call.as_ref().and_then(stop_id),
                            to_id: leg.to_estimated_call.as_ref().and_then(stop_id),
                            notices: info.messages,
                            cancelled,
                            roads: Vec::new(),
                            mode: parse_mode(&leg.mode),
                            polyline: leg.points_on_link.and_then(|p| p.points),
                            from_name: leg.from_place.name,
                            to_name: leg.to_place.name,
                            from_lat: leg.from_place.latitude,
                            from_lon: leg.from_place.longitude,
                            to_lat: leg.to_place.latitude,
                            to_lon: leg.to_place.longitude,
                            expected_start: leg.expected_start_time,
                            expected_end: leg.expected_end_time,
                            aimed_start: leg.aimed_start_time,
                            aimed_end: leg.aimed_end_time,
                            line: leg.line.map(|l| LineSummary {
                                id: l.id,
                                public_code: l.public_code,
                                name: l.name,
                            }),
                            boarding: leg.from_estimated_call.as_ref().and_then(|c| {
                                Some(Boarding {
                                    index: c.stop_position_in_pattern?,
                                    expected_arrival: c.expected_arrival_time.clone(),
                                    realtime: c.realtime.unwrap_or(false),
                                    approach: None,
                                })
                            }),
                            destination: leg
                                .from_estimated_call
                                .and_then(|ec| ec.destination_display)
                                .map(|d| d.front_text),
                            service_journey_id: leg.service_journey.map(|sj| sj.id),
                            service_date: leg.service_date,
                            intermediate_stops: leg
                                .intermediate_estimated_calls
                                .unwrap_or_default()
                                .into_iter()
                                .map(|ic| IntermediateStop {
                                    stop_id: Some(ic.quay.stop_place.id),
                                    cancelled: false,
                                    name: ic.quay.stop_place.name,
                                    index: None,
                                    realtime: None,
                                    position: ic
                                        .quay
                                        .longitude
                                        .zip(ic.quay.latitude)
                                        .map(|(lon, lat)| [lon, lat]),
                                    aimed_arrival: ic.aimed_arrival_time,
                                    expected_arrival: ic.expected_arrival_time,
                                    aimed_departure: ic.aimed_departure_time,
                                    expected_departure: ic.expected_departure_time,
                                })
                                .collect(),
                        }
                    })
                    .collect(),
            })
            .collect();

        Ok(JourneyResult { trip_patterns })
    }
}

use super::{
    ET_CLIENT_NAME, EnturClient,
    notices::{self, Situation},
};
use kyss_shared::{IntermediateStop, ServiceJourneyRealtime};
use serde::{Deserialize, Serialize};

const JOURNEY_PLANNER_URL: &str = "https://api.entur.io/journey-planner/v3/graphql";

const SERVICE_JOURNEY_QUERY: &str = r#"
query ServiceJourney($id: String!, $date: Date, $approach: Boolean!) {
  serviceJourney(id: $id) {
    situations { ...bulletin }
    journeyPattern @include(if: $approach) {
      stopToStopGeometries {
        fromQuay { id }
        toQuay { id }
        pointsOnLink { points }
      }
    }
    estimatedCalls(date: $date) {
      cancellation
      stopPositionInPattern
      realtime
      quay {
        id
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
"#;

#[derive(Serialize)]
struct GraphQLRequest {
    query: String,
    variables: ServiceJourneyVars,
}

#[derive(Serialize)]
struct ServiceJourneyVars {
    id: String,
    date: Option<chrono::NaiveDate>,
    approach: bool,
}

#[derive(Deserialize)]
struct GraphQLResponse {
    data: Option<SJData>,
    errors: Option<Vec<GraphQLError>>,
}

#[derive(Deserialize)]
struct GraphQLError {
    message: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SJData {
    service_journey: Option<RawServiceJourney>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawServiceJourney {
    #[serde(default)]
    situations: Vec<Situation>,
    journey_pattern: Option<Pattern>,
    estimated_calls: Vec<RawEstimatedCall>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawEstimatedCall {
    cancellation: Option<bool>,
    stop_position_in_pattern: Option<usize>,
    realtime: Option<bool>,
    quay: RawQuay,
    aimed_arrival_time: Option<String>,
    expected_arrival_time: Option<String>,
    aimed_departure_time: Option<String>,
    expected_departure_time: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawQuay {
    id: String,
    stop_place: RawStopPlace,
}

#[derive(Deserialize)]
struct RawStopPlace {
    id: Option<String>,
    name: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Pattern {
    stop_to_stop_geometries: Option<Vec<Option<Link>>>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Link {
    from_quay: Option<QuayRef>,
    to_quay: Option<QuayRef>,
    points_on_link: Option<Shape>,
}

#[derive(Deserialize)]
struct QuayRef {
    id: String,
}

#[derive(Deserialize)]
struct Shape {
    points: Option<String>,
}

fn time_ms(time: &Option<String>) -> Option<i64> {
    chrono::DateTime::parse_from_rfc3339(time.as_deref()?)
        .ok()
        .map(|t| t.timestamp_millis())
}

/// Follow contiguous, verified links back from the boarding quay. Include
/// the link crossing the ten-minute boundary, even if it started earlier.
fn approach(sj: &RawServiceJourney, boarding: usize) -> Option<Vec<String>> {
    let links = sj
        .journey_pattern
        .as_ref()?
        .stop_to_stop_geometries
        .as_ref()?;
    let calls = &sj.estimated_calls;
    let stop = calls.get(boarding)?;
    let arrival =
        time_ms(&stop.expected_arrival_time).or_else(|| time_ms(&stop.expected_departure_time))?;
    let cutoff = arrival - 10 * 60_000;
    let mut path = Vec::new();
    for i in (0..boarding).rev() {
        let (from, to) = (&calls[i], &calls[i + 1]);
        let Some(link) = links.get(i).and_then(Option::as_ref) else {
            break;
        };
        if from.stop_position_in_pattern != Some(i)
            || to.stop_position_in_pattern != Some(i + 1)
            || link.from_quay.as_ref().is_none_or(|q| q.id != from.quay.id)
            || link.to_quay.as_ref().is_none_or(|q| q.id != to.quay.id)
        {
            break;
        }
        let Some(points) = link.points_on_link.as_ref().and_then(|p| p.points.as_ref()) else {
            break;
        };
        path.push(points.clone());
        if time_ms(&from.expected_departure_time).is_none_or(|t| t <= cutoff) {
            break;
        }
    }
    path.reverse();
    Some(path)
}

impl EnturClient {
    pub async fn get_service_journey_realtime(
        &self,
        service_journey_id: &str,
        date: Option<chrono::NaiveDate>,
        boarding: Option<usize>,
    ) -> Result<ServiceJourneyRealtime, String> {
        let request = GraphQLRequest {
            query: format!("{SERVICE_JOURNEY_QUERY}{}", notices::FIELDS),
            variables: ServiceJourneyVars {
                id: service_journey_id.to_string(),
                date,
                approach: boarding.is_some(),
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
            .map_err(|e| format!("Service journey request failed: {}", e))?;

        let gql_resp: GraphQLResponse = resp
            .json()
            .await
            .map_err(|e| format!("Service journey parse failed: {}", e))?;

        if let Some(errors) = gql_resp.errors {
            let msgs: Vec<String> = errors.into_iter().map(|e| e.message).collect();
            return Err(format!("GraphQL errors: {}", msgs.join(", ")));
        }

        let data = gql_resp.data.ok_or("No data in service journey response")?;
        let sj = data.service_journey.ok_or("Service journey not found")?;

        let approach = boarding.and_then(|index| approach(&sj, index));
        let info = notices::relevant(
            sj.situations.iter(),
            service_journey_id,
            &date.map(|d| d.to_string()).unwrap_or_default(),
            sj.estimated_calls
                .first()
                .and_then(|c| c.expected_departure_time.as_deref())
                .unwrap_or_default(),
            sj.estimated_calls
                .last()
                .and_then(|c| c.expected_arrival_time.as_deref())
                .unwrap_or_default(),
        );
        let estimated_calls = sj
            .estimated_calls
            .into_iter()
            .map(|ec| IntermediateStop {
                cancelled: info.cancelled || ec.cancellation.unwrap_or(false),
                stop_id: ec.quay.stop_place.id,
                name: ec.quay.stop_place.name,
                index: ec.stop_position_in_pattern,
                realtime: ec.realtime,
                position: None,
                aimed_arrival: ec.aimed_arrival_time,
                expected_arrival: ec.expected_arrival_time,
                aimed_departure: ec.aimed_departure_time,
                expected_departure: ec.expected_departure_time,
            })
            .collect();

        Ok(ServiceJourneyRealtime {
            notices: info.messages,
            estimated_calls,
            approach,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn journey() -> RawServiceJourney {
        let times = [0, 5, 10, 17, 22];
        let calls = times.iter().enumerate().map(|(i, minute)| {
            let time = format!("2026-12-14T21:{minute:02}:00+01:00");
            json!({
                "quay": {"id": i.to_string(), "stopPlace": {"name":"Same stop name"}},
                "stopPositionInPattern": i, "expectedArrivalTime":time, "expectedDepartureTime":time
            })
        }).collect::<Vec<_>>();
        let links = (0..4)
            .map(|i| {
                json!({
                    "fromQuay":{"id":i.to_string()}, "toQuay":{"id":(i+1).to_string()},
                    "pointsOnLink":{"points":format!("link{i}")}
                })
            })
            .collect::<Vec<_>>();
        serde_json::from_value(json!({"estimatedCalls":calls,
            "journeyPattern":{"stopToStopGeometries":links}
        }))
        .unwrap()
    }

    #[test]
    fn include_the_link_crossing_the_cutoff_and_stop_at_boarding() {
        let trip = journey();
        assert_eq!(approach(&trip, 3).unwrap(), ["link1", "link2"]);
        assert_eq!(approach(&trip, 2).unwrap(), ["link0", "link1"]);
        assert!(approach(&trip, 0).unwrap().is_empty());
        assert_eq!(approach(&trip, 42), None);
    }

    #[test]
    fn do_not_draw_across_a_diversion() {
        let mut trip = journey();
        trip.estimated_calls[1].quay.id = "different".into();
        assert_eq!(approach(&trip, 3).unwrap(), ["link2"]);
        trip.estimated_calls[3].quay.id = "relocated".into();
        assert!(approach(&trip, 3).unwrap().is_empty());
    }
}

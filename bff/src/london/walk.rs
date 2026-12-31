//! One explicitly requested walk to a boarding point. Keep the origin out of
//! Kyss URLs, logs, journey cache and saved searches.
use super::{London, journey::encode, metres};
use crate::traffic::geometry::Point;
use axum::{
    Extension, Json,
    http::{StatusCode, header::CACHE_CONTROL},
    response::IntoResponse,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::sync::Arc;

#[derive(Deserialize)]
pub(super) struct Walk {
    from: Point,
    to: Point,
}

#[derive(Serialize)]
struct Directions {
    path: String,
    distance: u32,
    minutes: u32,
}

impl Walk {
    fn valid(&self) -> bool {
        [self.from, self.to]
            .iter()
            .all(|[lon, lat]| (51.2..=51.85).contains(lat) && (-0.65..=0.35).contains(lon))
            && metres(self.from, self.to) <= 3010.
    }

    fn directions(&self, journey: &Value) -> Option<Directions> {
        // Do not join separate legs or invent a crossing if TfL snaps a point
        // to a different stop, returns a bus or omits the pedestrian path.
        let [leg] = journey["legs"].as_array()?.as_slice() else {
            return None;
        };
        if leg["mode"]["id"] != "walking" {
            return None;
        }
        let mut points: Vec<Point> =
            serde_json::from_str(leg["path"]["lineString"].as_str()?).ok()?;
        for point in &mut points {
            point.swap(0, 1);
        }
        if metres(*points.first()?, self.from) > 30.
            || metres(*points.last()?, self.to) > 12.
            || points.iter().any(|&p| metres(self.from, p) > 7000.)
        {
            return None;
        }
        Some(Directions {
            path: encode(points.into_iter())?,
            distance: leg["distance"].as_f64()?.round() as u32,
            minutes: leg["duration"].as_u64()?.try_into().ok()?,
        })
    }
}

pub(super) async fn route(
    Extension(client): Extension<Arc<London>>,
    Json(walk): Json<Walk>,
) -> Result<impl IntoResponse, StatusCode> {
    if !walk.valid() {
        return Err(StatusCode::BAD_REQUEST);
    }
    let point = |[lon, lat]: Point| format!("{lat:.5},{lon:.5}");
    let data: Value = client
        .fetch(
            &format!(
                "Journey/JourneyResults/{}/to/{}",
                point(walk.from),
                point(walk.to)
            ),
            &[
                ("mode", "walking"),
                ("calcOneDirection", "true"),
                ("applyHtmlMarkup", "false"),
            ],
        )
        .await
        .ok_or(StatusCode::BAD_GATEWAY)?;
    let directions = data["journeys"]
        .as_array()
        .and_then(|list| list.iter().find_map(|j| walk.directions(j)))
        .ok_or(StatusCode::NOT_FOUND)?;
    Ok(([(CACHE_CONTROL, "private, no-store")], Json(directions)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const E: Point = [-0.19844, 51.48022];
    const F: Point = [-0.19812, 51.48023];

    #[test]
    fn only_short_london_walks() {
        assert!(Walk { from: E, to: F }.valid());
        for from in [[5.33, 60.39], [-0.1, 51.48], [51.48, -0.19]] {
            assert!(!Walk { from, to: F }.valid());
        }
    }

    #[test]
    fn keep_walking_detour_to_correct_bay_or_show_no_path() {
        let walk = Walk { from: E, to: F };
        let mut j = json!({"legs":[{"mode":{"id":"walking"}, "duration":1, "distance":122.,
            "path":{"lineString":"[[51.48022,-0.19844],[51.48047,-0.19761],[51.48023,-0.19812]]"}}]});
        let result = walk.directions(&j).unwrap();
        assert_eq!(result.distance, 122);
        assert_eq!(
            result.path,
            encode([E, [-0.19761, 51.48047], F].into_iter()).unwrap()
        );
        assert!(Walk { from: E, to: E }.directions(&j).is_none());
        j["legs"][0]["mode"]["id"] = json!("bus");
        assert!(walk.directions(&j).is_none());
        j["legs"][0]["mode"]["id"] = json!("walking");
        j["legs"][0]["path"]["lineString"] = json!("[]");
        assert!(walk.directions(&j).is_none());
    }
}

use crate::{
    entur::{
        EnturClient,
        board::{Boards, stop_id},
    },
    traffic::roads::Roads,
};
use axum::{
    Extension, Json, Router,
    extract::{Query, State},
    http::{StatusCode, header::CACHE_CONTROL},
    response::IntoResponse,
    routing::{get, post},
};
use kyss_shared::{BoardCall, JourneyOrigin, JourneyRequest, JourneyResult, TransportMode};
use std::sync::Arc;

async fn plan_journey(
    State(entur): State<EnturClient>,
    Extension(london): Extension<Arc<crate::london::London>>,
    Extension(roads): Extension<Roads>,
    Json(mut req): Json<JourneyRequest>,
) -> Result<impl IntoResponse, StatusCode> {
    let is_london = validate_origin(&req)?;
    let here = matches!(req.from, JourneyOrigin::Position(_));
    let mut result = if is_london {
        london.plan(req).await?
    } else {
        req.include_traffic &= stop_id(&req.to)
            && match &req.from {
                JourneyOrigin::Position(_) => true,
                JourneyOrigin::Stop(id) => stop_id(id),
            };
        norway(&entur, &roads, req).await?
    };
    if here {
        for trip in &mut result.trip_patterns {
            if let Some(first) = trip
                .legs
                .first_mut()
                .filter(|l| l.mode == TransportMode::Foot)
            {
                // A reverse-geocoded address is neither a stop link nor needed for display.
                first.from_id = None;
                first.from_name = "Her eg er".into();
            }
        }
    }
    Ok(([(CACHE_CONTROL, "private, no-store")], Json(result)))
}

fn validate_origin(req: &JourneyRequest) -> Result<bool, StatusCode> {
    if req.to.starts_with("ATH:")
        || matches!(&req.from, JourneyOrigin::Stop(id) if id.starts_with("ATH:"))
    {
        return Err(StatusCode::BAD_REQUEST);
    }
    let invalid = |id: &str| {
        (id.starts_with(kyss_shared::places::NORWAY) || id.starts_with(kyss_shared::places::LONDON))
            && kyss_shared::places::point(id).is_none()
    };
    if invalid(&req.to) || matches!(&req.from, JourneyOrigin::Stop(id) if invalid(id)) {
        return Err(StatusCode::BAD_REQUEST);
    }
    let london = kyss_shared::london::endpoint(&req.to);
    match &req.from {
        JourneyOrigin::Stop(id) if kyss_shared::london::endpoint(id) == london => Ok(london),
        JourneyOrigin::Position(p)
            if p.in_area(london)
                && (london
                    || stop_id(&req.to)
                    || kyss_shared::places::point(&req.to).is_some()) =>
        {
            Ok(london)
        }
        _ => Err(StatusCode::BAD_REQUEST),
    }
}

async fn norway(
    entur: &EnturClient,
    roads: &Roads,
    req: JourneyRequest,
) -> Result<JourneyResult, StatusCode> {
    let (traffic, map) = (req.include_traffic, req.include_geometry);
    let mut result = entur
        .plan_journey(req)
        .await
        .map_err(|_| StatusCode::BAD_GATEWAY)?;
    result.prioritise();
    if traffic {
        roads.enrich(&mut result).await;
        if !map {
            for leg in result.trip_patterns.iter_mut().flat_map(|p| &mut p.legs) {
                leg.polyline = None;
                for stop in &mut leg.intermediate_stops {
                    stop.position = None
                }
            }
        }
    }
    Ok(result)
}

#[derive(serde::Deserialize)]
struct Stops {
    from: String,
    to: String,
}

async fn board(
    State(entur): State<EnturClient>,
    Extension(cache): Extension<Arc<Boards>>,
    Query(stops): Query<Stops>,
) -> Result<Json<Vec<BoardCall>>, StatusCode> {
    if !stop_id(&stops.from) || !stop_id(&stops.to) || stops.from == stops.to {
        return Err(StatusCode::BAD_REQUEST);
    }
    entur
        .board(&cache, &stops.from, &stops.to)
        .await
        .map(Json)
        .ok_or(StatusCode::BAD_GATEWAY)
}

pub fn router() -> Router<EnturClient> {
    Router::new()
        .route(
            "/journey",
            post(plan_journey).layer(Extension(Roads::new())),
        )
        .route(
            "/board",
            get(board).layer(Extension(Arc::new(Boards::new(20, 32, 4)))),
        )
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    #[test]
    fn a_position_can_only_go_to_the_selected_provider() {
        let from = json!({"latitude":51.48002, "longitude":-0.19470});
        let here = json!({"latitude":60.3928, "longitude":5.325});
        let uk = "TFL:Stop:490G00013556:1013556";
        let no = "NSR:StopPlace:1234";
        let check = |from: Value, to: &str| {
            validate_origin(&serde_json::from_value(json!({"from":from,"to":to})).unwrap())
        };
        assert_eq!(check(from.clone(), uk), Ok(true));
        assert_eq!(check(here.clone(), no), Ok(false));
        assert_eq!(check(here.clone(), "NO:Place:58.15,8"), Ok(false));
        assert!(check(here.clone(), "NO:Place:51.5,0.01").is_err());
        assert!(check(json!("TFL:Place:51.5,0.01"), "NO:Place:58.15,8").is_err());
        assert!(check(from, no).is_err());
        assert!(check(here, uk).is_err());
        assert!(check(json!({"latitude":-0.1947, "longitude":51.48}), uk).is_err());
        assert!(check(json!(no), uk).is_err());
        assert_eq!(check(json!("NSR:StopPlace:1000"), no), Ok(false));
        assert_eq!(check(json!("TFL:Address:SW1A 1AA"), uk), Ok(true));
    }
}

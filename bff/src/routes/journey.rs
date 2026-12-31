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
    http::StatusCode,
    routing::{get, post},
};
use kyss_shared::{BoardCall, JourneyRequest, JourneyResult};
use std::sync::Arc;

async fn plan_journey(
    State(entur): State<EnturClient>,
    Extension(london): Extension<Arc<crate::london::London>>,
    Extension(roads): Extension<Roads>,
    Json(mut req): Json<JourneyRequest>,
) -> Result<Json<JourneyResult>, StatusCode> {
    let local = |s: &str| s.starts_with(kyss_shared::london::STOP);
    match (local(&req.from), local(&req.to)) {
        (true, true) => return london.plan(req).await.map(Json),
        (false, false) => (),
        _ => return Err(StatusCode::BAD_REQUEST),
    }
    req.include_traffic &= stop_id(&req.from) && stop_id(&req.to);
    let (traffic, map) = (req.include_traffic, req.include_geometry);
    let mut result = entur
        .plan_journey(req)
        .await
        .map_err(|_| StatusCode::BAD_GATEWAY)?;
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
    Ok(Json(result))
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

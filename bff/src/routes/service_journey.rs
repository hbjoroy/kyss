use crate::entur::{
    EnturClient,
    vehicles::{Position, TripKey},
};
use axum::{
    Json, Router,
    extract::{DefaultBodyLimit, Path, Query, State},
    http::StatusCode,
    routing::{get, post},
};
use kyss_shared::ServiceJourneyRealtime;

#[derive(serde::Deserialize)]
struct CallQuery {
    date: Option<chrono::NaiveDate>,
    boarding: Option<usize>,
}

async fn get_realtime(
    State(entur): State<EnturClient>,
    Path(id): Path<String>,
    Query(query): Query<CallQuery>,
) -> Result<Json<ServiceJourneyRealtime>, String> {
    let result = entur
        .get_service_journey_realtime(&id, query.date, query.boarding)
        .await?;
    Ok(Json(result))
}

async fn vehicles(
    State(entur): State<EnturClient>,
    Json(trips): Json<Vec<TripKey>>,
) -> Result<Json<Vec<Position>>, StatusCode> {
    // Never send an empty filter (the upstream API would return the whole fleet).
    if !(1..=8).contains(&trips.len())
        || trips.iter().enumerate().any(|(i, t)| {
            !t.id.contains(":ServiceJourney:")
                || t.id.len() > 200
                || trips[..i].iter().any(|prev| prev.id == t.id)
        })
    {
        return Err(StatusCode::BAD_REQUEST);
    }
    entur
        .positions(&trips)
        .await
        .map(Json)
        .map_err(|_| StatusCode::BAD_GATEWAY)
}

pub fn router() -> Router<EnturClient> {
    Router::new()
        .route("/service-journey/{id}", get(get_realtime))
        .route(
            "/vehicles",
            post(vehicles).layer(DefaultBodyLimit::max(4096)),
        )
}

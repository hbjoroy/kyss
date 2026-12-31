use crate::entur::EnturClient;
use axum::{
    Json, Router,
    extract::{Query, State},
    routing::get,
};
use kyss_shared::Stop;
use serde::Deserialize;

#[derive(Deserialize)]
pub struct SearchParams {
    q: String,
    area: Option<String>,
    lat: Option<f64>,
    lon: Option<f64>,
}

async fn search_stops(
    axum::Extension(london): axum::Extension<std::sync::Arc<crate::london::London>>,
    State(entur): State<EnturClient>,
    Query(params): Query<SearchParams>,
) -> Result<Json<Vec<Stop>>, axum::http::StatusCode> {
    use axum::http::StatusCode;
    match params.area.as_deref() {
        Some("london") => return london.search(&params.q).await.map(Json),
        None | Some("no") => (),
        _ => return Err(StatusCode::BAD_REQUEST),
    }
    let stops = entur
        .search_stops(&params.q, params.lat, params.lon)
        .await
        .map_err(|_| StatusCode::BAD_GATEWAY)?;
    Ok(Json(stops))
}

async fn search_input(
    london: axum::Extension<std::sync::Arc<crate::london::London>>,
    entur: State<EnturClient>,
    Json(params): Json<SearchParams>,
) -> Result<impl axum::response::IntoResponse, axum::http::StatusCode> {
    if params.q.len() > 160 {
        return Err(axum::http::StatusCode::BAD_REQUEST);
    }
    let hits = search_stops(london, entur, Query(params)).await?;
    Ok((
        [(axum::http::header::CACHE_CONTROL, "private, no-store")],
        hits,
    ))
}

pub fn router() -> Router<EnturClient> {
    Router::new()
        .route("/stops/search", get(search_stops).post(search_input))
        .layer(axum::extract::DefaultBodyLimit::max(2048))
}
